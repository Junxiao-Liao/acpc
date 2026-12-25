use std::time::{Duration, Instant};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::interactive::wait_for_file;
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

async fn events_until_finished(
    client: &HostClient,
    session: &str,
    turn: &str,
) -> anyhow::Result<Vec<Value>> {
    timeout(Duration::from_secs(20), async {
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
