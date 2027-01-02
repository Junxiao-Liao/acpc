use acpc_e2e::waiting::LONGEST_WAIT;
use std::time::Duration;

use acpc_core::LocalEventStore;
use acpc_e2e::acpc_world::{AcpcWorld, parse_jsonl, session_notices, split_earlier_conversation};
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeModelSpec, FakeOptionSpec, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::process_control::kill_process;
use anyhow::Context;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

use super::require;

fn scenario(world: &AcpcWorld, id: &str) -> Scenario {
    let mut scenario = Scenario::v1().session(&format!("{id}-native"));
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    scenario.records_file = Some(records_path(world, id).display().to_string());
    scenario.record_config_options = true;
    scenario.record_prompts = true;
    scenario.controls.models = ["small", "large"]
        .map(|id| FakeModelSpec {
            id: id.into(),
            name: id.into(),
            description: None,
        })
        .into();
    scenario.controls.current_model = "small".into();
    scenario.controls.current_effort = "low".into();
    scenario.controls.effort_options = ["low", "high"]
        .map(|value| FakeOptionSpec {
            value: value.into(),
            name: value.into(),
            description: None,
            group: None,
        })
        .into();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("answer"), finish()],
    }];
    scenario.repeat_last_prompt = true;
    scenario
}

fn records_path(world: &AcpcWorld, id: &str) -> std::path::PathBuf {
    world.path(&format!("{id}.jsonl"))
}

fn seed_working(world: &AcpcWorld) {
    let mut working = scenario(world, "working");
    let held = PromptScript {
        expect_text: Some("start".into()),
        ack: None,
        steps: vec![
            Step::WriteFile {
                path: world.path("started").display().to_string(),
                content: "started".into(),
            },
            Step::WaitCancel,
            Step::Finish {
                stop_reason: Some("cancelled".into()),
            },
        ],
    };
    working.prompts.insert(0, held);
    world.seed_fake_harness("working", &working);
    let mut other = scenario(world, "other");
    other.capabilities.system_prompt = true;
    world.seed_fake_harness("other", &other);
}

async fn start_working(world: &AcpcWorld, client: &HostClient) -> anyhow::Result<String> {
    let created = client
        .create_session(json!({"harness":"working","workspace":"."}))
        .await?;
    let id = require(created, 201)["id"]
        .as_str()
        .context("session ID")?
        .to_owned();
    require(client.submit_prompt(&id, "start").await?, 202);
    wait_for_file(&world.path("started"), 10).await?;
    Ok(id)
}

async fn change(client: &HostClient, id: &str, part: &str, body: Value) -> anyhow::Result<()> {
    let path = format!("/api/sessions/{id}/{part}");
    require(client.post_json(&path, body).await?, 200);
    Ok(())
}

async fn history(client: &HostClient, id: &str) -> anyhow::Result<Vec<Value>> {
    let events = require(client.events(id, Some(0)).await?, 200);
    Ok(serde_json::from_value(events)?)
}

async fn history_after(client: &HostClient, id: &str, turns: usize) -> anyhow::Result<Vec<Value>> {
    timeout(LONGEST_WAIT, async {
        loop {
            let events = history(client, id).await?;
            let ended = |event: &&Value| {
                event["kind"] == "prompt_finished" || event["kind"] == "prompt_cancelled"
            };
            if events.iter().filter(ended).count() == turns {
                return Ok(events);
            }
            sleep(Duration::from_millis(30)).await;
        }
    })
    .await?
}

fn next_turn(events: &[Value]) -> Vec<Value> {
    events
        .iter()
        .map(|event| &event["update"])
        .filter(|update| update["sessionUpdate"] == "next_turn_update")
        .map(|update| {
            json!([
                update["harnessId"],
                update["modelId"],
                update["thoughtLevel"]
            ])
        })
        .collect()
}

fn received(world: &AcpcWorld, id: &str) -> anyhow::Result<Vec<Value>> {
    let rows = parse_jsonl(&std::fs::read_to_string(records_path(world, id))?);
    let row = |row: Value| match row["kind"].as_str() {
        Some("set_config") => Some(json!([row["config"], row["value"]])),
        Some("prompt") => Some(row["text"].clone()),
        _ => None,
    };
    let rows = rows.into_iter().filter_map(row);
    Ok(rows.skip_while(|row| row != "start").collect())
}

#[tokio::test]
async fn a_change_while_the_agent_works_is_used_by_the_next_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_working(&world);
    let (host, client, _) = launch_host(&world, true).await?;
    let id = start_working(&world, &client).await?;
    change(&client, &id, "model", json!({"model_id":"missing"})).await?;
    change(&client, &id, "model", json!({"model_id":"large"})).await?;
    change(&client, &id, "effort", json!({"thought_level":"high"})).await?;
    change(&client, &id, "effort", json!({"thought_level":"high"})).await?;
    let before = history(&client, &id).await?;
    assert_eq!(
        next_turn(&before),
        [
            json!([null, "missing", null]),
            json!([null, "large", null]),
            json!([null, "large", "high"]),
        ]
    );
    assert_eq!(received(&world, "working")?, [json!("start")]);
    require(client.submit_prompt(&id, "go on").await?, 202);
    let after = history_after(&client, &id, 2).await?;
    assert_eq!(next_turn(&after).last(), Some(&json!([null, null, null])));
    assert_eq!(
        received(&world, "working")?,
        [
            json!("start"),
            json!(["model", "large"]),
            json!(["effort", "high"]),
            json!("go on"),
        ]
    );
    assert!(host.wait_exit(10).await?.success());
    Ok(())
}

#[tokio::test]
async fn another_harness_chosen_while_the_agent_works_gets_the_next_message() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    seed_working(&world);
    let (host, client, _) = launch_host(&world, true).await?;
    let id = start_working(&world, &client).await?;
    change(&client, &id, "model", json!({"model_id":"large"})).await?;
    change(&client, &id, "switch", json!({"harness":"other"})).await?;
    change(&client, &id, "model", json!({"model_id":"missing"})).await?;
    require(client.submit_prompt(&id, "go on").await?, 202);
    require(client.submit_prompt(&id, "and on").await?, 202);
    let events = history_after(&client, &id, 3).await?;
    assert_eq!(
        next_turn(&events),
        [
            json!([null, "large", null]),
            json!(["other", null, null]),
            json!(["other", "missing", null]),
            json!([null, null, null]),
        ]
    );
    let notices = session_notices(&events);
    assert!(
        notices
            .iter()
            .any(|notice| notice.starts_with("the model was not changed: ")),
        "{notices:?}"
    );
    assert_eq!(received(&world, "working")?, [json!("start")]);
    let rows = parse_jsonl(&std::fs::read_to_string(records_path(&world, "other"))?);
    let prompts: Vec<_> = rows
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str())
        .collect();
    let [first, second] = prompts.as_slice() else {
        anyhow::bail!("expected two prompts: {rows:?}");
    };
    let (earlier, message) = split_earlier_conversation(first);
    assert!(earlier.contains("start"), "{earlier}");
    assert_eq!((message, *second), ("go on", "and on"));
    assert!(host.wait_exit(10).await?.success());
    Ok(())
}

#[tokio::test]
async fn a_change_that_waited_when_the_host_was_killed_is_not_shown_any_more() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    seed_working(&world);
    let (host, client, _) = launch_host(&world, true).await?;
    let id = start_working(&world, &client).await?;
    change(&client, &id, "model", json!({"model_id":"large"})).await?;
    change(&client, &id, "model", json!({"model_id":"small"})).await?;
    change(&client, &id, "model", json!({"model_id":"large"})).await?;
    assert_eq!(
        next_turn(&history(&client, &id).await?),
        [
            json!([null, "large", null]),
            json!([null, null, null]),
            json!([null, "large", null]),
        ]
    );
    assert!(kill_process(host.pid()));
    host.wait_exit(10).await?;

    let store = LocalEventStore::open(&world.data_dir).await?;
    let session = id.parse()?;
    let lease = store.try_claim(session).await?.context("free session")?;
    let events = store.replay(session, 0).await?;
    let events: Vec<Value> = serde_json::from_value(serde_json::to_value(events)?)?;
    assert_eq!(next_turn(&events).last(), Some(&json!([null, null, null])));
    drop(lease);
    Ok(())
}
