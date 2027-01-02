use std::{fs, path::Path, time::Duration};

use acpc_e2e::{
    acpc_world::{AcpcWorld, parse_jsonl, split_earlier_conversation},
    fake_acp_env,
    fake_acp_spec::{PermissionStep, PromptScript, RpcErrorSpec, Scenario, Step, finish, text},
    host_client::{HostClient, HostResponse, SseStream, launch_host},
    resolve_fake_acp_bin,
};
use anyhow::Context;
use serde_json::{Value, json};
use tokio::{io::AsyncWriteExt, net::TcpListener, time::timeout};

fn script(prompt: &str, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: Some(prompt.into()),
        ack: None,
        steps,
    }
}

fn recording(world: &AcpcWorld, id: &str, mut scenario: Scenario) -> Scenario {
    scenario.session_id = format!("{id}-native");
    scenario.log_file = Some(world.path(&format!("{id}.log")).display().to_string());
    scenario.records_file = Some(world.path(&format!("{id}.jsonl")).display().to_string());
    scenario.record_session_params = true;
    scenario.record_prompts = true;
    scenario.reject_unmatched_responses = true;
    scenario
}

fn records(world: &AcpcWorld, id: &str) -> anyhow::Result<Vec<Value>> {
    let log = world.path(&format!("{id}.log"));
    if log.exists() {
        let text = fs::read_to_string(log)?;
        assert!(text.is_empty(), "{id} fixture violations: {text}");
    }
    let output = world.path(&format!("{id}.jsonl"));
    Ok(if output.exists() {
        parse_jsonl(&fs::read_to_string(output)?)
    } else {
        Vec::new()
    })
}

fn require(result: HostResponse, status: u16) -> Value {
    assert_eq!(result.status, status, "{result:?}");
    result.body
}

async fn register(client: &HostClient, id: &str, scenario: &Scenario) -> anyhow::Result<()> {
    let (key, value) = fake_acp_env(scenario);
    let body = json!({"command":resolve_fake_acp_bin(),"args":[],"env":{key:value},"login":null,"consumer_subscription":false});
    require(
        client
            .put_json(&format!("/api/harnesses/{id}"), body)
            .await?,
        204,
    );
    Ok(())
}

#[cfg(unix)]
fn add_outside_link(world: &AcpcWorld) -> anyhow::Result<Option<&'static str>> {
    fs::create_dir(world.path("outside"))?;
    std::os::unix::fs::symlink(world.path("outside"), world.workspace.join("outside-link"))?;
    Ok(Some("outside-link"))
}

#[cfg(not(unix))]
fn add_outside_link(_: &AcpcWorld) -> anyhow::Result<Option<&'static str>> {
    Ok(None)
}

async fn check_bad_session_requests(
    world: &AcpcWorld,
    client: &HostClient,
    token: &str,
) -> anyhow::Result<()> {
    let spawn = json!({"harness":"fixture","workspace":"project"});
    let wrong = HostClient::new(&client.base_url)?.with_token(&"z".repeat(64));
    require(wrong.create_session(spawn.clone()).await?, 401);
    require(wrong.get("/api/sessions").await?, 401);
    require(wrong.get("/api/harnesses").await?, 401);
    assert_eq!(require(client.get("/api/sessions").await?, 200), json!([]));
    let harnesses = require(client.get("/api/harnesses").await?, 200);
    let ids: Vec<_> = harnesses
        .as_array()
        .context("harness list")?
        .iter()
        .map(|row| row["id"].as_str())
        .collect();
    assert_eq!(ids, [Some("fixture")]);
    let url = format!("{}/api/sessions", client.base_url);
    let http = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()?;
    for (status, header, value) in [
        (403, "origin", "https://invalid.test".to_owned()),
        (400, "host", "localhost:1".to_owned()),
    ] {
        let response = http
            .post(&url)
            .bearer_auth(token)
            .header(header, value)
            .json(&spawn)
            .send()
            .await?;
        assert_eq!(response.status().as_u16(), status);
    }
    for workspace in [Some("../outside"), add_outside_link(world)?]
        .into_iter()
        .flatten()
    {
        require(
            client
                .create_session(json!({"harness":"fixture","workspace":workspace}))
                .await?,
            400,
        );
    }
    assert!(
        records(world, "fixture")?.is_empty(),
        "rejected requests launched a harness"
    );
    Ok(())
}

async fn next_event(feed: &mut SseStream) -> anyhow::Result<Value> {
    let frame = feed
        .next_event(10)
        .await?
        .context("host stopped sending session events")?;
    let row: Value = serde_json::from_str(&frame.data)?;
    assert_eq!(frame.event.as_deref(), Some("session_event"));
    assert_eq!(frame.id, row["seq"].as_i64());
    Ok(row)
}

async fn until(feed: &mut SseStream, condition: impl Fn(&Value) -> bool) -> anyhow::Result<Value> {
    timeout(Duration::from_secs(10), async {
        loop {
            let row = next_event(feed).await?;
            if condition(&row) {
                return Ok(row);
            }
        }
    })
    .await?
}

async fn replay(client: &HostClient, id: &str, cursor: i64) -> anyhow::Result<Vec<Value>> {
    Ok(serde_json::from_value(require(
        client.events(id, Some(cursor)).await?,
        200,
    ))?)
}

async fn submit(client: &HostClient, id: &str, prompt: &str) -> anyhow::Result<String> {
    let reply = require(client.submit_prompt(id, prompt).await?, 202);
    Ok(reply["turn_id"]
        .as_str()
        .context("turn ID missing")?
        .to_owned())
}

fn finished(row: &Value, turn: &str) -> bool {
    row["kind"] == "prompt_finished" && row["turn_id"] == turn
}

async fn a_switch_that_fails_after_the_turn_is_named(
    world: &AcpcWorld,
    client: &HostClient,
    id: &str,
    feed: &mut SseStream,
) -> anyhow::Result<()> {
    let base = format!("/api/sessions/{id}");
    let switch = format!("{base}/switch");
    let turn = submit(client, id, "first source prompt").await?;
    let pending = until(feed, |row| row["kind"] == "permission_requested").await?;
    let decision = pending["card"]["decision_id"]
        .as_str()
        .context("busy permission id")?;
    for harness in ["target", "target-error"] {
        let body = json!({"harness":harness});
        require(client.post_json(&switch, body).await?, 200);
    }
    assert!(records(world, "target-error")?.is_empty());
    let approved = require(
        client
            .post_json(
                &format!("{base}/permissions/{decision}"),
                json!({"decision":"approve"}),
            )
            .await?,
        200,
    );
    assert_eq!(approved["status"], "resolved");
    until(feed, |row| finished(row, &turn)).await?;
    let notice = until(feed, |row| {
        row["update"]["sessionUpdate"] == "session_notice"
    })
    .await?;
    let notice = notice["update"]["message"].as_str().context("notice")?;
    assert!(
        notice.starts_with("the harness was not changed: "),
        "{notice}"
    );
    until(feed, |row| {
        row["update"]["sessionUpdate"] == "next_turn_update"
    })
    .await?;
    Ok(())
}

async fn failed_switches_keep_the_harness(
    world: &AcpcWorld,
    client: &HostClient,
    token: &str,
    id: &str,
) -> anyhow::Result<()> {
    let switch = format!("/api/sessions/{id}/switch");
    let before_failure = replay(client, id, 0).await?;
    let unknown = format!("/api/sessions/{}/switch", uuid::Uuid::new_v4());
    require(
        client
            .post_json(&unknown, json!({"harness":"target"}))
            .await?,
        404,
    );
    for (status, body) in [
        (400, json!({"harness":"absent"})),
        (400, json!({"harness":"target","extra":true})),
        (409, json!({"harness":"fixture"})),
        (409, json!({"harness":"target-error"})),
    ] {
        require(client.post_json(&switch, body).await?, status);
    }
    let wrong = HostClient::new(&client.base_url)?;
    require(
        wrong
            .post_json(&switch, json!({"harness":"target"}))
            .await?,
        401,
    );
    let response = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()?
        .post(format!("{}{}", client.base_url, switch))
        .bearer_auth(token)
        .header("origin", "https://invalid.test")
        .json(&json!({"harness":"target"}))
        .send()
        .await?;
    assert_eq!(response.status().as_u16(), 403);
    assert!(records(world, "target")?.is_empty());
    assert_eq!(
        records(world, "target-error")?
            .iter()
            .filter(|row| row["kind"] == "session_new")
            .count(),
        2
    );
    assert_eq!(replay(client, id, 0).await?, before_failure);
    Ok(())
}

fn assert_target_binding(binding: &Value, id: &str, project: &Path) {
    assert_eq!(binding["logical_session_id"], id);
    assert_eq!(binding["kind"], "harness_bound");
    assert_eq!(binding["harness_id"], "target");
    assert_eq!(binding["native_session_id"], "target-native");
    assert_eq!(binding["cwd"].as_str().map(Path::new), Some(project));
}

async fn complete_gated_switch(
    client: &HostClient,
    gate: &TcpListener,
    id: &str,
    switch: &str,
    project: &Path,
    feed: &mut SseStream,
) -> anyhow::Result<String> {
    let surviving = submit(client, id, "source still works").await?;
    until(feed, |row| finished(row, &surviving)).await?;
    let original = replay(client, id, 0).await?;
    let cursor = original.last().context("missing prior history")?["seq"]
        .as_i64()
        .context("missing sequence")?;
    let request = client.post_json(switch, json!({"harness":"target"}));
    let admission = async {
        let (mut release, _) = timeout(Duration::from_secs(6), gate.accept()).await??;
        let waiting = submit(client, id, "after switch").await?;
        release.write_u8(1).await?;
        Ok::<_, anyhow::Error>(waiting)
    };
    let (switched, waiting) = tokio::try_join!(request, admission)?;
    assert_eq!(require(switched, 200), json!({"harness":"target"}));
    let queued = next_event(feed).await?;
    assert_eq!(queued["kind"], "prompt_queued");
    let compiled = next_event(feed).await?;
    let binding = next_event(feed).await?;
    let mode = next_event(feed).await?;
    assert_eq!(
        compiled,
        json!({"seq":cursor+2,"logical_session_id":id,"kind":"handoff_compiled","from_harness":"fixture","to_harness":"target","summarized":false})
    );
    assert_eq!(binding["seq"], cursor + 3);
    assert_target_binding(&binding, id, project);
    assert_eq!(mode["seq"], cursor + 4);
    assert_eq!(
        mode["update"],
        json!({"sessionUpdate":"current_mode_update","currentModeId":"manual"})
    );
    let recorded = [queued, compiled, binding, mode];
    assert_eq!(replay(client, id, cursor).await?[..4], recorded);
    Ok(waiting)
}

fn assert_handoff_records(world: &AcpcWorld, project: &Path) -> anyhow::Result<()> {
    let records = records(world, "target")?;
    let opened: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "session_new")
        .collect();
    assert_eq!(opened.len(), 1);
    assert_eq!(opened[0]["cwd"].as_str().map(Path::new), Some(project));
    assert!(
        opened[0]["additional_directories"].is_null()
            || opened[0]["additional_directories"] == json!([])
    );
    assert_eq!(opened[0]["system_text"], "");
    let prompts: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .collect();
    assert_eq!(prompts.len(), 1);
    let (artifact, message) =
        split_earlier_conversation(prompts[0]["text"].as_str().context("missing prompt")?);
    assert_eq!(message, "after switch");
    assert!(artifact.contains("first source prompt") && artifact.contains("source still works"));
    assert_eq!(prompts[0]["session_id"], "target-native");
    let source = self::records(world, "fixture")?;
    let prompts: Vec<_> = source
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .map(|row| row["text"].as_str())
        .collect();
    assert_eq!(
        prompts,
        [Some("first source prompt"), Some("source still works")]
    );
    Ok(())
}

#[tokio::test]
async fn local_host_commits_handoff_only_after_target_is_ready() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let project = world.workspace.join("project");
    fs::create_dir(&project)?;
    let project = dunce::canonicalize(&project)?;
    let mut source = Scenario::v1();
    source.prompts = vec![
        script(
            "first source prompt",
            vec![
                Step::Permission(PermissionStep {
                    id: "host-first".into(),
                    title: "Source decision".into(),
                    command: Some("echo fixture".into()),
                    expect_outcome: Some("selected".into()),
                    expect_option_id: Some("once".into()),
                    ..PermissionStep::default()
                }),
                text("first source answer"),
                finish(),
            ],
        ),
        script(
            "source still works",
            vec![text("second source answer"), finish()],
        ),
    ];
    world.seed_fake_harness("fixture", &recording(&world, "fixture", source));
    let (host, client, token) = launch_host(&world, true).await?;
    check_bad_session_requests(&world, &client, &token).await?;
    let gate = TcpListener::bind(("127.0.0.1", 0)).await?;
    let mut target = Scenario::v2();
    target.capabilities.system_prompt = true;
    target.emit_session_new_idle = false;
    target.session_new_gate = Some(gate.local_addr()?);
    target.prompts = vec![PromptScript {
        steps: vec![text("target answer"), finish()],
        ..PromptScript::default()
    }];
    register(&client, "target", &recording(&world, "target", target)).await?;
    let mut error = Scenario::v2();
    error.session_new_error = Some(RpcErrorSpec {
        code: -32000,
        message: "fixture refused target open".into(),
        data: None,
    });
    register(
        &client,
        "target-error",
        &recording(&world, "target-error", error),
    )
    .await?;
    let opened = require(
        client
            .create_session(json!({"harness":"fixture","workspace":"project"}))
            .await?,
        201,
    );
    let id = opened["id"].as_str().context("logical session id")?;
    let base = format!("/api/sessions/{id}");
    let switch = format!("{base}/switch");
    let mut feed = client.stream_sse(id).await?;
    a_switch_that_fails_after_the_turn_is_named(&world, &client, id, &mut feed).await?;
    failed_switches_keep_the_harness(&world, &client, &token, id).await?;
    let follow_up = complete_gated_switch(&client, &gate, id, &switch, &project, &mut feed).await?;
    until(&mut feed, |row| finished(row, &follow_up)).await?;
    drop(feed);
    require(client.delete(&base).await?, 204);
    let outcome = host.wait_exit(15).await?;
    assert!(outcome.success(), "host did not stop: {}", outcome.stderr);
    assert_handoff_records(&world, &project)?;
    let errors = acpc_e2e::db_fixtures::logged_errors(&world.data_dir).await?;
    let named = "harness switch not completed: failed";
    assert!(
        errors.iter().any(|error| error["message"] == named),
        "{named:?} is not logged: {errors:?}"
    );
    assert!(
        !json!(errors).to_string().contains("fixture refused"),
        "the words of the harness are in the log database: {errors:?}"
    );
    Ok(())
}
