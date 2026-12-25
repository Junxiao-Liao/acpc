#![cfg(target_os = "linux")]

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use acpc_e2e::fake_acp_spec::{
    FakeModelSpec, FakeOptionSpec, PermissionStep, PromptScript, Scenario, Step, finish,
};
use acpc_e2e::hosted_support::HostedHost;
use acpc_e2e::target_binary;
use anyhow::{Context, ensure};
use reqwest::{Method, Response, StatusCode};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::time::{sleep, timeout};

const DEADLINE: Duration = Duration::from_secs(10);
const PROMPT_TEXT: &str = "hold this secret turn open";
const LIMIT: usize = 8;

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
    let root = TempDir::new()?;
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
            "image": format!("sha256:{}", "ab".repeat(32)),
            "command": target_binary("container_agent").display().to_string(),
            "args": [
                scenario_path.display().to_string(),
                target_binary("fake_acp").display().to_string(),
            ],
        }))?,
    )?;
    Ok(SecretFixture {
        root,
        scenario: scenario_path,
        runtime: runtime_path,
    })
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |duration| duration.as_millis() as i64)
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
    let deadline = Instant::now() + Duration::from_secs(5);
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

#[tokio::test]
async fn secret_chat_limit_rejects_ninth_and_close_reclaims_slot() -> anyhow::Result<()> {
    let fixture = write_fixture(Vec::new())?;
    let (host, token) =
        HostedHost::start_secret_chat_host(fixture.root.path(), &fixture.runtime, &[]).await?;
    let mut ids = Vec::new();
    for _ in 0..LIMIT {
        let (status, body) = create_chat(&host, &token).await?;
        assert_eq!(status, StatusCode::CREATED, "{body}");
        let id = body["id"].as_str().context("missing chat id")?.to_owned();
        let expires_at_ms = body["expires_at_ms"]
            .as_i64()
            .context("missing expires_at_ms")?;
        assert!(
            expires_at_ms > now_ms(),
            "expires_at_ms {expires_at_ms} not in the future"
        );
        ids.push(id);
    }
    assert_eq!(
        ids.iter().collect::<BTreeSet<_>>().len(),
        LIMIT,
        "chat ids were not distinct: {ids:?}"
    );
    let (status, body) = create_chat(&host, &token).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{body}");
    let text = body.as_str().context("conflict body was not text")?;
    assert!(
        text.contains("temporary chat limit reached"),
        "unexpected conflict body: {text}"
    );
    let removed = ids[0].clone();
    let (status, body) = host
        .api_json(
            Method::DELETE,
            &format!("/api/secret-chats/{removed}"),
            &token,
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(
        chat_status(&host, &token, &removed).await?,
        StatusCode::NOT_FOUND
    );
    let (status, body) = create_chat(&host, &token).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let replacement = body["id"].as_str().context("missing chat id")?.to_owned();
    assert!(
        !ids.contains(&replacement),
        "replacement id reused an existing id"
    );
    assert_eq!(
        chat_status(&host, &token, &replacement).await?,
        StatusCode::OK
    );
    logout(&host, &token).await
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
            "secret chat stream stayed open past expiry teardown"
        );
        match stream.next_event(DEADLINE).await? {
            Some(_) => continue,
            None => break,
        }
    }
    Ok(())
}

async fn wait_for_released_slot(host: &HostedHost, token: &str) -> anyhow::Result<String> {
    let deadline = Instant::now() + DEADLINE;
    let replacement = loop {
        ensure!(
            Instant::now() < deadline,
            "expired secret chat never released its slot"
        );
        let (status, body) = create_chat(host, token).await?;
        if status == StatusCode::CREATED {
            break body["id"].as_str().context("missing chat id")?.to_owned();
        }
        assert_eq!(
            status,
            StatusCode::CONFLICT,
            "unexpected create status while waiting for the slot: {body}"
        );
        sleep(Duration::from_millis(50)).await;
    };
    Ok(replacement)
}

async fn assert_every_slot_refills(host: &HostedHost, token: &str) -> anyhow::Result<()> {
    let created =
        futures_util::future::join_all((0..LIMIT).map(|_| create_chat(host, token))).await;
    let mut refilled = Vec::new();
    for outcome in created {
        let (status, body) = outcome?;
        assert_eq!(
            status,
            StatusCode::CREATED,
            "slot refill failed; the expired chat permit must have leaked: {body}"
        );
        refilled.push(body["id"].as_str().context("missing chat id")?.to_owned());
    }
    assert_eq!(
        refilled.iter().collect::<BTreeSet<_>>().len(),
        LIMIT,
        "refilled chat ids were not distinct: {refilled:?}"
    );
    let (status, body) = create_chat(host, token).await?;
    assert_eq!(
        status,
        StatusCode::CONFLICT,
        "ninth chat accepted after refilling every slot: {body}"
    );
    Ok(())
}

#[tokio::test]
async fn secret_chat_expiry_stops_active_turn_stream_and_releases_slot() -> anyhow::Result<()> {
    let prompts = vec![PromptScript {
        expect_text: Some(PROMPT_TEXT.into()),
        ack: None,
        steps: vec![Step::Permission(PermissionStep {
            id: "secret-expiry-permission".into(),
            title: "Hold the secret turn open".into(),
            ..PermissionStep::default()
        })],
    }];
    let fixture = write_fixture(prompts)?;
    let env = vec![("ACPC_SECRET_CHAT_LIFETIME_MS".to_owned(), "3000".to_owned())];
    let (host, token) =
        HostedHost::start_secret_chat_host(fixture.root.path(), &fixture.runtime, &env).await?;
    let (status, body) = create_chat(&host, &token).await?;
    assert_eq!(status, StatusCode::CREATED, "{body}");
    let id = body["id"].as_str().context("missing chat id")?.to_owned();
    let expires_at_ms = body["expires_at_ms"]
        .as_i64()
        .context("missing expires_at_ms")?;
    let lifetime = expires_at_ms - now_ms();
    assert!(
        (2000..4000).contains(&lifetime),
        "expires_at_ms did not reflect the 3000ms override: {lifetime}"
    );
    let (status, body) = host
        .api_json(
            Method::POST,
            &format!("/api/secret-chats/{id}/prompts"),
            &token,
            Some(&json!({"text": PROMPT_TEXT})),
        )
        .await?;
    assert_eq!(status, StatusCode::ACCEPTED, "{body}");
    assert!(
        body["turn_id"]
            .as_str()
            .is_some_and(|turn| !turn.is_empty()),
        "missing turn id: {body}"
    );
    let mut stream = open_stream(&host, &token, &id).await?;
    assert_permission_requested(&mut stream).await?;
    assert_stream_closes(&mut stream).await?;
    assert_eq!(
        chat_status(&host, &token, &id).await?,
        StatusCode::NOT_FOUND
    );
    let (status, _) = host
        .api_json(
            Method::POST,
            &format!("/api/secret-chats/{id}/prompts"),
            &token,
            Some(&json!({"text": PROMPT_TEXT})),
        )
        .await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    let replacement = wait_for_released_slot(&host, &token).await?;
    assert_container_scan_matches(&fixture.scenario).await?;
    let (status, body) = host
        .api_json(
            Method::DELETE,
            &format!("/api/secret-chats/{replacement}"),
            &token,
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_no_container_orphans(&fixture.scenario).await?;
    assert_every_slot_refills(&host, &token).await?;
    logout(&host, &token).await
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
