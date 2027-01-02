use std::fs;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::connect;
use acpc_e2e::fake_acp_spec::{PermissionStep, PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::{SseEvent, SseStream, launch_host};
use acpc_e2e::waiting::LONGEST_WAIT;
use anyhow::{Context, ensure};
use serde_json::{Value, json};

fn permission(name: &str, no_wait: bool) -> Step {
    Step::Permission(PermissionStep {
        id: name.into(),
        title: name.into(),
        command: Some(format!("echo {name}")),
        no_wait,
        ..PermissionStep::default()
    })
}

async fn next_row(
    stream: &mut SseStream,
    is_wanted: impl Fn(&SseEvent, &Value) -> bool,
) -> anyhow::Result<Value> {
    loop {
        let event = stream
            .next_event(LONGEST_WAIT.as_secs())
            .await?
            .context("the stream ended")?;
        let row = serde_json::from_str(&event.data)?;
        if is_wanted(&event, &row) {
            return Ok(row);
        }
    }
}

#[tokio::test]
async fn an_answer_is_refused_while_the_next_request_cannot_be_saved() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    fs::create_dir(world.workspace.join("project"))?;
    let disk_is_full = world.path("disk-is-full");
    let mut scenario = Scenario::v1();
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            permission("first", true),
            Step::WaitFile {
                path: disk_is_full.display().to_string(),
                timeout_ms: None,
            },
            permission("second", false),
            text("both are answered"),
            finish(),
        ],
    }];
    world.seed_fake_harness("asking", &scenario);
    let (host, client, _) = launch_host(&world, true).await?;
    let opened = client
        .create_session(json!({"harness":"asking","workspace":"project"}))
        .await?;
    let id = opened.body["id"].as_str().context("no session")?.to_owned();
    let mut stream = client.stream_sse(&id).await?;
    let sent = client.submit_prompt(&id, "ask twice").await?;
    ensure!(sent.ok(), "{sent:?}");

    let is_request = |_: &SseEvent, row: &Value| row["kind"] == "permission_requested";
    let answer = async |request: &Value| {
        let decision = request["card"]["decision_id"].as_str().unwrap_or_default();
        let path = format!("/api/sessions/{id}/permissions/{decision}");
        client.post_json(&path, json!({"decision":"approve"})).await
    };
    let first = next_row(&mut stream, is_request).await?;
    let connection = connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER disk_is_full BEFORE INSERT ON session_events \
             BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
            (),
        )
        .await?;
    fs::write(&disk_is_full, "")?;
    next_row(&mut stream, |event, row| {
        event.event.as_deref() == Some("storage_problem") && !row["error"].is_null()
    })
    .await?;
    let refused = answer(&first).await?;
    ensure!(!refused.ok(), "{refused:?}");

    connection.execute("DROP TRIGGER disk_is_full", ()).await?;
    let second = next_row(&mut stream, is_request).await?;
    let answered = answer(&second).await?;
    ensure!(answered.ok(), "{answered:?}");
    next_row(&mut stream, |_, row| row["kind"] == "prompt_finished").await?;
    ensure!(host.wait_exit(15).await?.success());
    world.assert_clean_fixture();
    Ok(())
}
