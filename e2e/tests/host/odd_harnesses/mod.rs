mod native_lists;

use acpc_e2e::waiting::LONGEST_WAIT;
use std::collections::BTreeMap;
use std::time::Duration;

use acpc_e2e::acpc_world::{AcpcWorld, session_notices};
use acpc_e2e::fake_acp_spec::{
    AttachScript, PermissionStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::host_client::{HostClient, launch_host};
use serde_json::{Value, json};
use tokio::time::{Instant, sleep};

async fn wait_history(
    client: &HostClient,
    session: &str,
    wanted: impl Fn(&Value) -> bool,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + LONGEST_WAIT;
    loop {
        let events = client.events(session, Some(0)).await?.body;
        if events
            .as_array()
            .is_some_and(|rows| rows.iter().any(&wanted))
        {
            return Ok(());
        }
        anyhow::ensure!(Instant::now() < deadline, "event missing in {events}");
        sleep(Duration::from_millis(30)).await;
    }
}

fn odd_harness(turns_by_first_message: Vec<(&str, Vec<Vec<Step>>)>) -> Scenario {
    let mut scenario = Scenario::v1().named("odd").session("odd-session");
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    scenario.prompts_by_task = turns_by_first_message
        .into_iter()
        .map(|(message, turns)| {
            let scripts = turns.into_iter().map(|steps| PromptScript {
                steps,
                ..PromptScript::default()
            });
            (message.to_owned(), scripts.collect())
        })
        .collect::<BTreeMap<_, _>>();
    scenario
}

async fn open_session(world: &AcpcWorld, client: &HostClient) -> anyhow::Result<String> {
    std::fs::create_dir(world.workspace.join("project"))?;
    let created = client
        .create_session(json!({"harness": "odd", "workspace": "project"}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    Ok(created.body["id"].as_str().expect("session").to_owned())
}

async fn send(client: &HostClient, session: &str, message: &str) -> anyhow::Result<()> {
    let sent = client.submit_prompt(session, message).await?;
    assert_eq!(sent.status, 202, "{sent:?}");
    Ok(())
}

fn says(event: &Value, wanted: &str) -> bool {
    event["update"]["content"]["text"] == wanted
}

async fn session_after_a_crash(message_waits: bool) -> anyhow::Result<Vec<Value>> {
    let world = AcpcWorld::new();
    let release = world.path("crash-now").display().to_string();
    let crash = vec![
        text("working"),
        Step::WaitFile {
            path: release.clone(),
            timeout_ms: Some(20_000),
        },
        Step::Exit { code: 7 },
    ];
    let next = vec![
        vec![text("still here"), finish()],
        vec![text("all of it"), finish()],
    ];
    let harness = odd_harness(vec![("crash", vec![crash]), ("go on", next)]);
    world.seed_fake_harness("odd", &harness);
    let (host, client, _) = launch_host(&world, true).await?;
    let session = open_session(&world, &client).await?;
    send(&client, &session, "crash").await?;
    wait_history(&client, &session, |event| says(event, "working")).await?;
    if message_waits {
        send(&client, &session, "go on").await?;
        std::fs::write(&release, "")?;
    } else {
        std::fs::write(&release, "")?;
        wait_history(&client, &session, |event| event["kind"] == "prompt_failed").await?;
        send(&client, &session, "go on").await?;
    }
    wait_history(&client, &session, |event| says(event, "still here")).await?;
    send(&client, &session, "and on").await?;
    wait_history(&client, &session, |event| says(event, "all of it")).await?;
    let events = client.events(&session, Some(0)).await?.body;
    assert!(host.wait_exit(15).await?.success());
    Ok(events.as_array().cloned().unwrap_or_default())
}

#[tokio::test]
async fn a_crash_in_a_turn_keeps_the_session_open() -> anyhow::Result<()> {
    let events = session_after_a_crash(false).await?;
    let failed = events
        .iter()
        .filter(|event| event["kind"] == "prompt_failed")
        .collect::<Vec<_>>();
    assert_eq!(failed.len(), 1, "{events:?}");
    let reason = failed[0]["reason"].as_str().unwrap_or_default();
    assert!(reason.contains("exited with code 7"), "{reason}");
    Ok(())
}

#[tokio::test]
async fn a_message_that_waits_during_a_crash_is_answered() -> anyhow::Result<()> {
    let events = session_after_a_crash(true).await?;
    for (kind, count) in [
        ("prompt_cancelled", 1),
        ("prompt_failed", 0),
        ("queued_prompt_discarded", 0),
    ] {
        let found = events.iter().filter(|event| event["kind"] == kind).count();
        assert_eq!(found, count, "{kind} in {events:?}");
    }
    Ok(())
}

#[tokio::test]
async fn lines_that_are_no_messages_are_skipped() -> anyhow::Result<()> {
    let line = |text: &str| Step::StdoutLine { text: text.into() };
    let world = AcpcWorld::new();
    let odd_lines = vec![
        line(""),
        line("npm notice a new version is there"),
        line("{\"level\":\"info\"}"),
        line("{\"jsonrpc\":\"2.0\",\"id\":4711,\"result\":{}}"),
        line("{\"jsonrpc\":\"2.0\",\"method\":\"session/update\",\"params\":7}"),
        text("finished anyway"),
        finish(),
    ];
    let large_line = vec![
        Step::LargeUpdate { megabytes: 65 },
        text("finished after it"),
        finish(),
    ];
    let mut harness = odd_harness(vec![("odd lines", vec![odd_lines, large_line])]);
    harness.startup = vec![line("Welcome to the odd agent")];
    world.seed_fake_harness("odd", &harness);
    let (host, client, _) = launch_host(&world, true).await?;
    let session = open_session(&world, &client).await?;
    send(&client, &session, "odd lines").await?;
    wait_history(&client, &session, |event| says(event, "finished anyway")).await?;
    let events =
        serde_json::from_value::<Vec<Value>>(client.events(&session, Some(0)).await?.body)?;
    let told = session_notices(&events);
    assert_eq!(
        told,
        ["The harness wrote a line that is no message: Welcome to the odd agent"]
    );
    send(&client, &session, "large line").await?;
    wait_history(&client, &session, |event| says(event, "finished after it")).await?;
    let events =
        serde_json::from_value::<Vec<Value>>(client.events(&session, Some(0)).await?.body)?;
    let told = session_notices(&events);
    assert_eq!(
        told.last().copied(),
        Some("One message of the harness was too large and was left out"),
        "{told:?}"
    );
    assert!(host.wait_exit(15).await?.success());
    Ok(())
}

#[tokio::test]
async fn an_unusable_answer_fails_only_its_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let bad_answers = (1..9).map(|id| Step::StdoutLine {
        text: json!({"jsonrpc": "2.0", "id": id, "result": {}, "error": {}}).to_string(),
    });
    let harness = odd_harness(vec![(
        "bad answer",
        vec![bad_answers.collect(), vec![text("fine"), finish()]],
    )]);
    world.seed_fake_harness("odd", &harness);
    let (host, client, _) = launch_host(&world, true).await?;
    let session = open_session(&world, &client).await?;
    send(&client, &session, "bad answer").await?;
    wait_history(&client, &session, |event| event["kind"] == "prompt_failed").await?;
    send(&client, &session, "good answer").await?;
    wait_history(&client, &session, |event| says(event, "fine")).await?;
    assert!(host.wait_exit(15).await?.success());
    Ok(())
}

#[tokio::test]
async fn a_request_between_two_messages_is_refused_and_named() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let late = PermissionStep {
        id: "late".into(),
        title: "Tidy up later".into(),
        command: Some("rm -r build".into()),
        no_wait: true,
        ..PermissionStep::default()
    };
    let answer_ended = world.path("answer-ended");
    let turn = vec![
        text("done"),
        finish(),
        Step::WaitFile {
            path: answer_ended.display().to_string(),
            timeout_ms: None,
        },
        Step::Permission(late),
    ];
    let harness = odd_harness(vec![("work", vec![turn])]);
    world.seed_fake_harness("odd", &harness);
    let (host, client, _) = launch_host(&world, true).await?;
    let session = open_session(&world, &client).await?;
    send(&client, &session, "work").await?;
    wait_history(&client, &session, |event| {
        event["kind"] == "prompt_finished"
    })
    .await?;
    std::fs::write(&answer_ended, "ended")?;
    let notice = "Refused, because no answer was running: Tidy up later";
    wait_history(&client, &session, |event| {
        event["update"]["message"] == notice
    })
    .await?;
    assert!(host.wait_exit(15).await?.success());
    Ok(())
}
