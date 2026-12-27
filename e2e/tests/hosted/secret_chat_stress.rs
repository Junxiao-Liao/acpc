#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use acpc_e2e::fake_acp_spec::{
    FakeModelSpec, FakeOptionSpec, PermissionStep, PromptScript, Scenario, Step, finish,
};
use acpc_e2e::hosted_support::cloud_runtime::private_folder;
use acpc_e2e::hosted_support::{EMAIL, HostedFixture, HostedHost, SECOND_EMAIL, native_auth};
use acpc_e2e::target_binary;
use anyhow::{Context, ensure};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

const DEADLINE: Duration = Duration::from_secs(10);
const PROMPT_TEXT: &str = "hold this secret turn open";
const CHATS_PER_PERSON: usize = 32;

struct SecretFixture {
    root: TempDir,
    scenario: PathBuf,
    runtime: PathBuf,
}

fn option(value: &str) -> FakeOptionSpec {
    FakeOptionSpec {
        value: value.into(),
        name: value.into(),
        description: None,
        group: None,
    }
}

fn write_fixture(prompts: Vec<PromptScript>) -> anyhow::Result<SecretFixture> {
    let root = acpc_e2e::temporary_folder()?;
    let scenario_path = root.path().join("secret-scenario.json");
    let mut scenario = Scenario::v2();
    scenario.session_id = "secret-fixture-session".into();
    scenario.validate_initialize_hybrid = true;
    scenario.expect_elicitation_capability = Some(true);
    scenario.expect_plain_mcp_boundary = true;
    scenario.validate_prompt_shape = true;
    scenario.controls.models = ["alpha-fast", "beta-deep"]
        .into_iter()
        .map(|id| FakeModelSpec {
            id: id.into(),
            name: id.into(),
            description: None,
        })
        .collect();
    scenario.controls.current_model = "alpha-fast".into();
    scenario.controls.current_effort = "medium".into();
    scenario.controls.effort_options = ["low", "medium", "high"].into_iter().map(option).collect();
    scenario.prompts = prompts;
    std::fs::write(&scenario_path, scenario.to_json())?;
    let runtime_path = root.path().join("runtime.json");
    std::fs::write(
        &runtime_path,
        serde_json::to_vec(&json!({
            "podman": target_binary("mock_podman").display().to_string(),
            "folder": private_folder(&root.path().join("agents"))?,
            "harnesses": [],
            "agents_memory_mb": 64 * 1024,
            "own_harnesses": {"agent": {
                "image": format!("sha256:{}", "ab".repeat(32)),
                "command": target_binary("container_agent").display().to_string(),
                "args": [
                    scenario_path.display().to_string(),
                    target_binary("fake_acp").display().to_string(),
                ],
            }},
        }))?,
    )?;
    Ok(SecretFixture {
        root,
        scenario: scenario_path,
        runtime: runtime_path,
    })
}

fn id_of(chat: &Value) -> anyhow::Result<&str> {
    chat["id"].as_str().context("missing chat id")
}

async fn create_chat(host: &HostedHost, token: &str) -> anyhow::Result<(StatusCode, Value)> {
    host.api_json(Method::POST, "/api/secret-chats", token, None)
        .await
}

async fn chat_status(host: &HostedHost, token: &str, id: &str) -> anyhow::Result<StatusCode> {
    Ok(host
        .api_json(
            Method::GET,
            &format!("/api/secret-chats/{id}/status"),
            token,
            None,
        )
        .await?
        .0)
}

async fn logout(host: &HostedHost, token: &str) -> anyhow::Result<()> {
    let status = host
        .client
        .post(host.url("/api/auth/logout"))
        .bearer_auth(token)
        .timeout(DEADLINE)
        .send()
        .await?
        .status();
    assert_eq!(status, StatusCode::NO_CONTENT);
    Ok(())
}

struct SseReader {
    response: Response,
    buffer: Vec<u8>,
}

impl SseReader {
    fn new(response: Response) -> Self {
        Self {
            response,
            buffer: Vec::new(),
        }
    }

    async fn next_event(&mut self, window: Duration) -> anyhow::Result<Option<Value>> {
        loop {
            if let Some(end) = self.buffer.windows(2).position(|pair| pair == b"\n\n") {
                let block: Vec<u8> = self.buffer.drain(..end + 2).collect();
                if let Some(value) = parse_sse_block(&block)? {
                    return Ok(Some(value));
                }
                continue;
            }
            let chunk = timeout(window, self.response.chunk())
                .await
                .context("timed out waiting for SSE bytes")??;
            match chunk {
                Some(bytes) => self.buffer.extend_from_slice(&bytes),
                None => return Ok(None),
            }
        }
    }
}

fn parse_sse_block(block: &[u8]) -> anyhow::Result<Option<Value>> {
    let text = String::from_utf8_lossy(block);
    let mut event = None;
    let mut data = Vec::new();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("event:") {
            event = Some(rest.trim().to_owned());
        } else if let Some(rest) = line.strip_prefix("data:") {
            data.push(rest.trim().to_owned());
        }
    }
    if event.as_deref() != Some("session_event") {
        return Ok(None);
    }
    let joined = data.join("\n");
    Ok(Some(serde_json::from_str(&joined)?))
}

async fn open_stream(host: &HostedHost, token: &str, id: &str) -> anyhow::Result<SseReader> {
    let response = timeout(
        DEADLINE,
        host.client
            .get(host.url(&format!("/api/secret-chats/{id}/stream")))
            .bearer_auth(token)
            .send(),
    )
    .await
    .context("stream open exceeded deadline")??;
    assert_eq!(response.status(), StatusCode::OK);
    Ok(SseReader::new(response))
}

#[cfg(target_os = "linux")]
fn pids_with_environ_needle(needle: &[u8]) -> Vec<u32> {
    let mut hits = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/proc") {
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Some(pid) = name.to_str().and_then(|text| text.parse::<u32>().ok()) else {
                continue;
            };
            if pid == std::process::id() {
                continue;
            }
            let Ok(environ) = std::fs::read(entry.path().join("environ")) else {
                continue;
            };
            if needle.is_empty() {
                continue;
            }
            if environ.windows(needle.len()).any(|window| window == needle) {
                hits.push(pid);
            }
        }
    }
    hits
}

#[cfg(not(target_os = "linux"))]
fn pids_with_environ_needle(_needle: &[u8]) -> Vec<u32> {
    Vec::new()
}

async fn assert_no_container_orphans(scenario: &Path) -> anyhow::Result<()> {
    let needle = scenario.display().to_string().into_bytes();
    let deadline = Instant::now() + Duration::from_secs(20);
    loop {
        let hits = pids_with_environ_needle(&needle);
        if hits.is_empty() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("container agent processes survived teardown: {hits:?}");
        }
        sleep(Duration::from_millis(50)).await;
    }
}

async fn assert_container_scan_matches(scenario: &Path) -> anyhow::Result<()> {
    let needle = scenario.display().to_string().into_bytes();
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let hits = pids_with_environ_needle(&needle);
        if !hits.is_empty() {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!(
                "environ scan never matched the live container agent; orphan assertion is blind"
            );
        }
        sleep(Duration::from_millis(25)).await;
    }
}

async fn running_chats(host: &HostedHost, token: &str) -> anyhow::Result<Vec<Value>> {
    let (status, listed) = host
        .api_json(Method::GET, "/api/secret-chats", token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {listed}");
    listed.as_array().cloned().context("list was not an array")
}

async fn create_many(host: &HostedHost, token: &str) -> anyhow::Result<Vec<String>> {
    let created =
        futures_util::future::try_join_all((0..CHATS_PER_PERSON).map(|_| create_chat(host, token)))
            .await?;
    created
        .into_iter()
        .map(|(status, body)| {
            ensure!(status == StatusCode::CREATED, "{status} {body}");
            Ok(id_of(&body)?.to_owned())
        })
        .collect()
}

async fn create_once_one_is_unused(host: &HostedHost, token: &str) -> anyhow::Result<String> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let (status, body) = create_chat(host, token).await?;
        if status == StatusCode::CREATED {
            return Ok(id_of(&body)?.to_owned());
        }
        ensure!(
            status == StatusCode::CONFLICT && Instant::now() < deadline,
            "{status} {body}"
        );
        sleep(Duration::from_millis(50)).await;
    }
}

#[tokio::test]
async fn one_more_chat_than_a_person_may_have_ends_the_unused_one() -> anyhow::Result<()> {
    let runtime = write_fixture(Vec::new())?;
    let mut fixture = HostedFixture::auth(runtime.root.path()).await?;
    let host = fixture.start_with_secret_chats(&runtime.runtime).await?;
    let token = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let neighbour = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let mut ids = create_many(&host, &token).await?;
    let mut streams =
        futures_util::future::try_join_all(ids.iter().map(|id| open_stream(&host, &token, id)))
            .await?;
    let (status, body) = create_chat(&host, &token).await?;
    assert_eq!(
        (status, body),
        (StatusCode::CONFLICT, json!("temporary chat limit reached"))
    );
    let (status, body) = create_chat(&host, &neighbour).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(
        running_chats(&host, &neighbour).await?,
        [json!({"id":id_of(&body)?,"title":null})]
    );
    drop(streams.remove(7));
    let ended = ids.remove(7);
    ids.push(create_once_one_is_unused(&host, &token).await?);
    let running: BTreeSet<_> = running_chats(&host, &token)
        .await?
        .iter()
        .map(|chat| Ok(id_of(chat)?.to_owned()))
        .collect::<anyhow::Result<_>>()?;
    assert_eq!(running, ids.into_iter().collect());
    assert_eq!(
        chat_status(&host, &token, &ended).await?,
        StatusCode::NOT_FOUND
    );
    drop(streams);
    host.stop().await
}

async fn assert_permission_requested(stream: &mut SseReader) -> anyhow::Result<()> {
    let deadline = Instant::now() + DEADLINE;
    let permission = loop {
        ensure!(
            Instant::now() < deadline,
            "permission_requested never arrived on the secret chat stream"
        );
        let event = stream
            .next_event(DEADLINE)
            .await?
            .context("stream ended before permission_requested")?;
        if event["kind"] == "permission_requested" {
            break event;
        }
    };
    assert_eq!(
        permission["card"]["title"].as_str().unwrap_or_default(),
        "Hold the secret turn open",
        "unexpected permission card: {permission}"
    );
    Ok(())
}

async fn assert_stream_closes(stream: &mut SseReader) -> anyhow::Result<()> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        ensure!(
            Instant::now() < deadline,
            "secret chat stream stayed open after its chat ended"
        );
        match stream.next_event(DEADLINE).await? {
            Some(_) => continue,
            None => break,
        }
    }
    Ok(())
}

async fn answer_a_long_form(
    host: &HostedHost,
    token: &str,
    id: &str,
) -> anyhow::Result<StatusCode> {
    let answer = json!({"action":"accept","content":{"answer":"a".repeat(20_000)}});
    Ok(host
        .api_json(
            Method::POST,
            &format!("/api/secret-chats/{id}/forms/{}", uuid::Uuid::new_v4()),
            token,
            Some(&answer),
        )
        .await?
        .0)
}

#[tokio::test]
async fn a_chat_is_found_again_until_the_last_sign_in_is_signed_out() -> anyhow::Result<()> {
    let prompts = vec![PromptScript {
        expect_text: Some(PROMPT_TEXT.into()),
        ack: None,
        steps: vec![Step::Permission(PermissionStep {
            id: "secret-held-permission".into(),
            title: "Hold the secret turn open".into(),
            ..PermissionStep::default()
        })],
    }];
    let runtime = write_fixture(prompts)?;
    let mut fixture = HostedFixture::auth(runtime.root.path()).await?;
    let host = fixture.start_with_secret_chats(&runtime.runtime).await?;
    let laptop = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let phone = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let neighbour = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let (status, body) = create_chat(&host, &laptop).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = id_of(&body)?.to_owned();
    let (status, body) = host
        .api_json(
            Method::POST,
            &format!("/api/secret-chats/{id}/prompts"),
            &laptop,
            Some(&json!({"text": PROMPT_TEXT})),
        )
        .await?;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert_eq!(
        running_chats(&host, &phone).await?,
        [json!({"id":id,"title":PROMPT_TEXT})]
    );
    assert!(running_chats(&host, &neighbour).await?.is_empty());
    assert_eq!(
        answer_a_long_form(&host, &phone, &id).await?,
        StatusCode::OK
    );
    logout(&host, &laptop).await?;
    let mut stream = open_stream(&host, &phone, &id).await?;
    assert_permission_requested(&mut stream).await?;
    assert_container_scan_matches(&runtime.scenario).await?;
    logout(&host, &phone).await?;
    assert_stream_closes(&mut stream).await?;
    assert_no_container_orphans(&runtime.scenario).await?;
    let again = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    assert!(running_chats(&host, &again).await?.is_empty());
    assert_eq!(
        chat_status(&host, &again, &id).await?,
        StatusCode::NOT_FOUND
    );
    host.stop().await
}

#[tokio::test]
async fn chats_and_works_on_the_server_refuse_a_research() -> anyhow::Result<()> {
    let prompts = vec![PromptScript {
        expect_text: Some(PROMPT_TEXT.into()),
        ack: None,
        steps: vec![finish()],
    }];
    let fixture = write_fixture(prompts)?;
    let (host, token) =
        HostedHost::start_secret_chat_host(fixture.root.path(), &fixture.runtime, &[]).await?;
    for (collection, title) in [
        ("/api/secret-chats", None),
        ("/api/works", Some(json!({"title":"Hosted"}))),
    ] {
        let (status, created) = host
            .api_json(Method::POST, collection, &token, title.as_ref())
            .await?;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let id = created["id"].as_str().context("missing id")?;
        let prompts = format!("{collection}/{id}/prompts");
        let (status, refusal) = host
            .api_json(
                Method::POST,
                &prompts,
                &token,
                Some(&json!({"text":"look it up","research":{"depth":"standard"}})),
            )
            .await?;
        assert_eq!(status, StatusCode::CONFLICT, "{collection}: {refusal}");
        assert_eq!(
            refusal, "deep research needs web access, which chats on this server do not have",
            "{collection}"
        );
        let (status, accepted) = host
            .api_json(
                Method::POST,
                &prompts,
                &token,
                Some(&json!({"text":PROMPT_TEXT})),
            )
            .await?;
        assert_eq!(status, StatusCode::ACCEPTED, "{collection}: {accepted}");
    }
    logout(&host, &token).await
}
