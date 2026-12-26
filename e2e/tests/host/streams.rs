use std::{fs, sync::Arc, time::Duration};

use acpc_e2e::{
    acpc_world::{AcpcWorld, parse_jsonl},
    db_fixtures::connect,
    fake_acp_spec::{PermissionStep, PromptScript, Scenario, Step, finish, text},
    host_client::{HostClient, SseStream, WsStream, launch_host},
};
use acpc_protocol::remote_work::MAX_BRIDGE_MESSAGE_BYTES;
use anyhow::Context;
use serde_json::{Value, json};
use tokio::{sync::Barrier, time::timeout};
use tokio_tungstenite::tungstenite::{Error, protocol::frame::coding::CloseCode};

const LIVE_REPLY: &str = "caf\u{e9} \u{1f469}\u{1f3fd}\u{200d}\u{1f4bb}";

fn fixture(world: &AcpcWorld) {
    let mut scenario = Scenario::v1();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.records_file = Some(world.path("requests.jsonl").display().to_string());
    scenario.record_prompts = true;
    scenario.reject_unmatched_responses = true;
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("first prompt".into()),
            ack: None,
            steps: vec![
                Step::Permission(PermissionStep {
                    id: "fixture-permission".into(),
                    title: "Fixture command".into(),
                    command: Some("echo fixture".into()),
                    expect_outcome: Some("selected".into()),
                    expect_option_id: Some("once".into()),
                    ..PermissionStep::default()
                }),
                text("first answer"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("resumed stream prompt".into()),
            ack: None,
            steps: vec![text(LIVE_REPLY), finish()],
        },
    ];
    world.seed_fake_harness("fixture", &scenario);
}

async fn sse_next(stream: &mut SseStream) -> anyhow::Result<Value> {
    let frame = stream.next_event(10).await?.context("missing SSE event")?;
    assert_eq!(frame.event.as_deref(), Some("session_event"));
    let value: Value = serde_json::from_str(&frame.data)?;
    assert_eq!(frame.id, value["seq"].as_i64());
    Ok(value)
}

async fn ws_next(stream: &mut WsStream) -> anyhow::Result<Value> {
    let frame = stream
        .next_text(10)
        .await?
        .context("WebSocket closed before next event")?;
    Ok(serde_json::from_str(&frame)?)
}

fn terminal(row: &Value, turn: &str) -> bool {
    row["kind"] == "prompt_finished" && row["turn_id"] == turn
}

async fn submit(client: &HostClient, id: &str, prompt: &str) -> anyhow::Result<String> {
    let response = client.submit_prompt(id, prompt).await?;
    assert_eq!(response.status, 202, "{response:?}");
    Ok(response.body["turn_id"]
        .as_str()
        .context("missing turn ID")?
        .to_owned())
}

async fn events(client: &HostClient, id: &str, after: i64) -> anyhow::Result<Vec<Value>> {
    let response = client.events(id, Some(after)).await?;
    assert_eq!(response.status, 200, "{response:?}");
    Ok(serde_json::from_value(response.body)?)
}

fn assert_contiguous(rows: &[Value], first: i64) {
    for (offset, row) in rows.iter().enumerate() {
        assert_eq!(row["seq"], first + offset as i64);
    }
}

#[tokio::test]
async fn host_live_sse_and_websocket_match_persisted_history() -> anyhow::Result<()> {
    Box::pin(timeout(Duration::from_secs(45), verify_streams())).await??;
    Ok(())
}

async fn receive_until_permission(
    sse: &mut SseStream,
    received: &mut Vec<Value>,
) -> anyhow::Result<String> {
    loop {
        let row = sse_next(sse).await?;
        let ready = (row["kind"] == "permission_requested")
            .then(|| row["card"]["decision_id"].as_str())
            .flatten()
            .map(str::to_owned);
        received.push(row);
        if let Some(ready) = ready {
            return Ok(ready);
        }
    }
}

async fn assert_concurrent_approvals_resolve_once(
    client: &HostClient,
    id: &str,
    decision: &str,
) -> anyhow::Result<()> {
    let listed = client.get("/api/sessions").await?;
    assert_eq!(listed.body[0]["working"], true, "{listed:?}");
    let cards = client.get(&format!("/api/sessions/{id}/decisions")).await?;
    assert_eq!(cards.status, 200, "{cards:?}");
    let pending = cards.body.as_array().context("missing pending cards")?;
    assert_eq!(pending.len(), 1);
    assert_eq!(pending[0]["type"], "permission");
    assert_eq!(pending[0]["card"]["decision_id"], decision);
    let decision_path = format!("/api/sessions/{id}/permissions/{decision}");
    let start = Arc::new(Barrier::new(2));
    let approve = || async {
        start.wait().await;
        client
            .post_json(&decision_path, json!({"decision":"approve"}))
            .await
    };
    let (one, two) = tokio::try_join!(approve(), approve())?;
    assert_eq!(one.status, 200, "{one:?}");
    assert_eq!(two.status, 200, "{two:?}");
    let mut outcomes = [one.body["status"].as_str(), two.body["status"].as_str()];
    outcomes.sort();
    assert_eq!(outcomes, [Some("already_resolved"), Some("resolved")]);
    Ok(())
}

async fn assert_sse_reconnect_replays_tail(
    client: &HostClient,
    id: &str,
    saved: &[Value],
) -> anyhow::Result<()> {
    let mut reconnected = client.reconnect_sse(id, 2).await?;
    for expected in &saved[2..] {
        assert_eq!(&sse_next(&mut reconnected).await?, expected);
    }
    drop(reconnected);
    Ok(())
}

async fn assert_websocket_replays_tail_and_rejects_input(
    client: &HostClient,
    token: &str,
    id: &str,
    saved: &[Value],
) -> anyhow::Result<()> {
    let path = format!("/api/sessions/{id}/ws?after_seq=2");
    let Err(failure) = WsStream::connect(&client.base_url, &path, None).await else {
        anyhow::bail!("unauthenticated WebSocket was accepted");
    };
    let Some(Error::Http(response)) = failure.downcast_ref::<Error>() else {
        return Err(failure);
    };
    assert_eq!(response.status(), 401);
    let mut websocket = WsStream::connect(&client.base_url, &path, Some(token)).await?;
    for expected in &saved[2..] {
        assert_eq!(&ws_next(&mut websocket).await?, expected);
    }
    websocket.send_text("test application input").await?;
    assert_eq!(websocket.wait_close(10).await?, CloseCode::Policy);
    assert_eq!(events(client, id, 0).await?, saved);
    Ok(())
}

async fn assert_live_websocket_matches_history(
    client: &HostClient,
    token: &str,
    id: &str,
    saved: &[Value],
    first_turn: &str,
) -> anyhow::Result<()> {
    let cursor = saved.last().context("empty event history")?["seq"]
        .as_i64()
        .context("missing event sequence")?;
    let path = format!("/api/sessions/{id}/ws?after_seq={cursor}");
    let mut live = WsStream::connect(&client.base_url, &path, Some(token)).await?;
    let other = submit(client, id, "resumed stream prompt").await?;
    assert_ne!(other, first_turn);
    let mut tail = Vec::new();
    loop {
        let next = ws_next(&mut live).await?;
        let done = terminal(&next, &other);
        tail.push(next);
        if done {
            break;
        }
    }
    assert_contiguous(&tail, cursor + 1);
    assert_eq!(events(client, id, cursor).await?, tail);
    assert!(
        tail.iter()
            .any(|row| row["update"]["content"]["text"] == LIVE_REPLY)
    );
    drop(live);
    Ok(())
}

fn assert_only_two_prompts_reached_fixture(world: &AcpcWorld) -> anyhow::Result<()> {
    let records = parse_jsonl(&fs::read_to_string(world.path("requests.jsonl"))?);
    let prompts: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .map(|row| row["text"].as_str())
        .collect();
    assert_eq!(
        prompts,
        [Some("first prompt"), Some("resumed stream prompt")]
    );
    Ok(())
}

async fn receive_until_finished(
    sse: &mut SseStream,
    turn: &str,
    received: &mut Vec<Value>,
) -> anyhow::Result<()> {
    loop {
        let row = sse_next(sse).await?;
        let done = terminal(&row, turn);
        received.push(row);
        if done {
            return Ok(());
        }
    }
}

async fn create_fixture_session(client: &HostClient) -> anyhow::Result<String> {
    let opened = client
        .create_session(json!({"harness":"fixture","workspace":"project"}))
        .await?;
    assert_eq!(opened.status, 201, "{opened:?}");
    let id = opened.body["id"].as_str().context("missing session ID")?;
    Ok(id.to_owned())
}

async fn verify_streams() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    fs::create_dir(world.workspace.join("project"))?;
    fixture(&world);
    let (host, client, token) = launch_host(&world, true).await?;
    let id = &create_fixture_session(&client).await?;
    let mut sse = client.stream_sse(id).await?;
    let first = sse_next(&mut sse).await?;
    let second = sse_next(&mut sse).await?;
    assert_eq!(first["kind"], "session_created");
    assert_eq!(second["kind"], "harness_bound");
    let mut received = vec![first, second];
    let first_turn = submit(&client, id, "first prompt").await?;
    let decision = receive_until_permission(&mut sse, &mut received).await?;
    assert_concurrent_approvals_resolve_once(&client, id, &decision).await?;
    receive_until_finished(&mut sse, &first_turn, &mut received).await?;
    drop(sse);
    let saved = events(&client, id, 0).await?;
    assert_eq!(received, saved);
    assert_contiguous(&saved, 1);
    assert_eq!(
        saved
            .iter()
            .filter(|row| row["kind"] == "permission_resolved")
            .count(),
        1
    );
    assert_sse_reconnect_replays_tail(&client, id, &saved).await?;
    assert_websocket_replays_tail_and_rejects_input(&client, &token, id, &saved).await?;

    assert_live_websocket_matches_history(&client, &token, id, &saved, &first_turn).await?;
    let closed = host.wait_exit(15).await?;
    assert!(closed.success(), "host did not stop: {}", closed.stderr);
    assert_only_two_prompts_reached_fixture(&world)?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_huge_answer_is_shortened_only_for_the_bridge() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    fs::create_dir(world.workspace.join("project"))?;
    let answer = "every word counts ".repeat(40_000);
    let mut scenario = Scenario::v1();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text(&answer), finish()],
    }];
    world.seed_fake_harness("fixture", &scenario);
    let (host, client, token) = launch_host(&world, true).await?;
    let id = create_fixture_session(&client).await?;
    let turn = submit(&client, &id, "hello").await?;
    let path = format!("/api/sessions/{id}/stream?after_seq=0");
    let mut answers = Vec::new();
    for path in [path.clone(), format!("{path}&for_bridge=true")] {
        let mut stream = SseStream::connect(&client.base_url, &path, Some(&token)).await?;
        let mut received = Vec::new();
        receive_until_finished(&mut stream, &turn, &mut received).await?;
        assert_contiguous(&received, 1);
        let largest = received.iter().map(|row| row.to_string().len()).max();
        let text: String = received
            .iter()
            .filter_map(|row| row["update"]["content"]["text"].as_str())
            .collect();
        answers.push((largest.unwrap_or_default(), text));
    }
    let [(_, whole), (largest, shortened)] = answers.as_slice() else {
        anyhow::bail!("two streams were read");
    };
    assert_eq!(*whole, answer);
    assert!(*largest < MAX_BRIDGE_MESSAGE_BYTES, "{largest}");
    assert!(
        shortened.starts_with("every word counts every word")
            && shortened.ends_with("[The rest is only on the computer that runs this session.]"),
        "{} bytes",
        shortened.len()
    );
    assert!(host.wait_exit(15).await?.success());
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_full_disk_is_told_to_the_open_page() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    fs::create_dir(world.workspace.join("project"))?;
    fixture(&world);
    let (host, client, token) = launch_host(&world, true).await?;
    let id = create_fixture_session(&client).await?;
    let head = events(&client, &id, 0).await?.len();
    let connection = connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER disk_is_full BEFORE INSERT ON session_events \
             BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
            (),
        )
        .await?;
    let path = format!("/api/sessions/{id}/stream?after_seq={head}");
    let mut stream = SseStream::connect(&client.base_url, &path, Some(&token)).await?;
    let refused = client.submit_prompt(&id, "resumed stream prompt").await?;
    assert!(!refused.ok(), "{refused:?}");
    for error in [json!("database or disk is full"), Value::Null] {
        let frame = stream.next_event(10).await?.context("missing SSE event")?;
        assert_eq!(frame.event.as_deref(), Some("storage_problem"));
        let update: Value = serde_json::from_str(&frame.data)?;
        assert_eq!(update["error"], error);
        assert_eq!(update["seq"], 0);
    }
    connection.execute("DROP TRIGGER disk_is_full", ()).await?;
    assert!(host.wait_exit(15).await?.success());
    Ok(())
}
