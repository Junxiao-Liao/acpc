use acpc_e2e::waiting::LONGEST_WAIT;
use std::time::{Duration, Instant};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{AttachScript, PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::process_control::kill_process;
use anyhow::Context;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

const STEERING_RESPONSE_LIMIT: Duration = Duration::from_secs(10);
const LATE_STEERING_RESPONSE_MS: u64 = 30_000;

fn silent_steering_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = Scenario::v2();
    scenario.capabilities.mid_turn_steer = true;
    scenario.steer.accept = true;
    scenario.steer.response_delay_ms = LATE_STEERING_RESPONSE_MS;
    scenario.steer.validate_session_params = true;
    scenario.steer.count_file = Some(world.path("steer-count").display().to_string());
    scenario.cancel.validate_notification = true;
    scenario.cancel.validate_session_params = true;
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("start".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: world.path("first-turn-active").display().to_string(),
                    content: "active".into(),
                },
                Step::WaitSteer { count: Some(1) },
                Step::WaitCancel,
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        },
        PromptScript {
            expect_text: Some("correct course".into()),
            ack: None,
            steps: vec![text("fallback answer"), finish()],
        },
    ];
    scenario
}

async fn submit(client: &HostClient, session: &str, prompt: &str) -> anyhow::Result<String> {
    let submitted = client.submit_prompt(session, prompt).await?;
    assert_eq!(submitted.status, 202, "{submitted:?}");
    Ok(submitted.body["turn_id"]
        .as_str()
        .context("submitted turn has no ID")?
        .to_owned())
}

async fn withdrawn(client: &HostClient, session: &str, turn: &str) -> anyhow::Result<bool> {
    let reply = client.cancel_turn(session, turn).await?;
    assert!(reply.status < 300, "{reply:?}");
    reply.body["requested"]
        .as_bool()
        .context("cancel reply has no result")
}

async fn events_until_finished(
    client: &HostClient,
    session: &str,
    turn: &str,
) -> anyhow::Result<Vec<Value>> {
    timeout(LONGEST_WAIT, async {
        loop {
            let events = client.events(session, Some(0)).await?;
            assert_eq!(events.status, 200, "{events:?}");
            let rows = events.body.as_array().context("event list")?.clone();
            if rows
                .iter()
                .any(|row| row["kind"] == "prompt_finished" && row["turn_id"] == turn)
            {
                return Ok(rows);
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("the follow-up prompt never finished")?
}

#[tokio::test]
async fn unresponsive_native_steer_times_out_cancels_and_reprompts() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("steered", &silent_steering_scenario(&world));
    let (host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"steered","workspace":"."}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    let session = created.body["id"].as_str().context("session ID")?;
    let first = submit(&client, session, "start").await?;
    wait_for_file(&world.path("first-turn-active"), 10).await?;
    let steered_at = Instant::now();
    let follow_up = submit(&client, session, "correct course").await?;
    wait_for_file(&world.path("steer-count"), 10).await?;
    assert!(
        !withdrawn(&client, session, &follow_up).await?,
        "a message the harness already has was taken back"
    );
    let events = events_until_finished(&client, session, &follow_up).await?;
    assert!(
        steered_at.elapsed() >= STEERING_RESPONSE_LIMIT,
        "the running turn was cancelled before the harness could answer"
    );

    let turns: Vec<_> = events
        .iter()
        .filter_map(|event| Some((event["kind"].as_str()?, event["turn_id"].as_str()?)))
        .filter(|(kind, _)| kind.starts_with("prompt_") && *kind != "prompt_queued")
        .collect();
    assert_eq!(
        turns,
        [
            ("prompt_submitted", first.as_str()),
            ("prompt_cancel_requested", first.as_str()),
            ("prompt_cancelled", first.as_str()),
            ("prompt_submitted", follow_up.as_str()),
            ("prompt_finished", follow_up.as_str()),
        ],
        "{events:?}"
    );
    assert!(
        events
            .iter()
            .any(|event| event["update"]["content"]["text"] == "fallback answer"),
        "{events:?}"
    );
    assert_eq!(std::fs::read_to_string(world.path("steer-count"))?, "1");
    let outcome = host.wait_exit(10).await?;
    assert!(
        outcome.success(),
        "host shutdown failed: {}",
        outcome.stderr
    );
    world.assert_clean_fixture();
    Ok(())
}

fn slowly_cancelled_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("start".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: world.path("first-turn-active").display().to_string(),
                    content: "active".into(),
                },
                Step::WaitCancel,
                Step::WaitFile {
                    path: world.path("let-go").display().to_string(),
                    timeout_ms: Some(10_000),
                },
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        },
        PromptScript {
            expect_text: Some("keep this".into()),
            ack: None,
            steps: vec![text("kept answer"), finish()],
        },
    ];
    scenario
}

#[tokio::test]
async fn a_waiting_message_can_be_taken_back_before_it_is_sent() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("slow", &slowly_cancelled_scenario(&world));
    let (host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"slow","workspace":"."}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    let session = created.body["id"].as_str().context("session ID")?;
    submit(&client, session, "start").await?;
    wait_for_file(&world.path("first-turn-active"), 10).await?;
    let taken_back = submit(&client, session, "take this back").await?;
    let kept = submit(&client, session, "keep this").await?;
    assert!(withdrawn(&client, session, &taken_back).await?);
    assert!(!withdrawn(&client, session, &taken_back).await?);
    std::fs::write(world.path("let-go"), "go")?;

    let events = events_until_finished(&client, session, &kept).await?;
    let of_taken_back: Vec<_> = events
        .iter()
        .filter(|event| event["turn_id"] == taken_back.as_str())
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(
        of_taken_back,
        ["prompt_queued", "queued_prompt_discarded"],
        "{events:?}"
    );
    assert!(
        !withdrawn(&client, session, &kept).await?,
        "a finished message was taken back"
    );
    let outcome = host.wait_exit(10).await?;
    assert!(
        outcome.success(),
        "host shutdown failed: {}",
        outcome.stderr
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn messages_that_waited_when_the_host_was_killed_come_back_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = slowly_cancelled_scenario(&world);
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    world.seed_fake_harness("slow", &scenario);
    let (host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"slow","workspace":"."}))
        .await?;
    let session = created.body["id"].as_str().context("session ID")?;
    submit(&client, session, "start").await?;
    wait_for_file(&world.path("first-turn-active"), 10).await?;
    submit(&client, session, "then this").await?;
    submit(&client, session, "and that").await?;
    assert!(kill_process(host.pid()));
    host.wait_exit(10).await?;

    let (host, client, _) = launch_host(&world, true).await?;
    let resume = format!("/api/sessions/{session}/resume");
    let resumed = client.post_json(&resume, json!({})).await?;
    assert_eq!(resumed.status, 201, "{resumed:?}");
    let unsent = &resumed.body["unsent_messages"];
    assert_eq!(unsent, &json!(["then this", "and that"]));
    let events = client.events(session, Some(0)).await?;
    let events = events.body.as_array().context("event list")?;
    let count = |kind: &str| events.iter().filter(|event| event["kind"] == kind).count();
    assert_eq!(count("queued_prompt_discarded"), 2, "{events:?}");
    assert_eq!(count("prompt_submitted"), 1, "{events:?}");
    let release = format!("/api/sessions/{session}/release");
    assert_eq!(client.post_json(&release, json!({})).await?.status, 204);
    let again = client.post_json(&resume, json!({})).await?;
    assert_eq!(again.body, json!({"id":session}));
    assert!(host.wait_exit(10).await?.success());
    Ok(())
}
