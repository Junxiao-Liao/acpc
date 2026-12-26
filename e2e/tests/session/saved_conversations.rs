use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::FakeVersion;
use acpc_e2e::host_client::launch_host;
use acpc_e2e::orchestration_support::read_jsonl;
use anyhow::Context;
use serde_json::{Value, json};

use crate::recovery::recovery_scenario;

async fn conversation_the_harness_cannot_load() -> anyhow::Result<(AcpcWorld, String)> {
    let world = AcpcWorld::new();
    let scenario = recovery_scenario(&world, FakeVersion::V1);
    world.seed_fake_harness("forgetful", &scenario);
    let first = world.prompt("forgetful", "first").await;
    assert!(first.success(), "{}", first.stderr);
    let session_id = first.session_id().context("missing session id")?;
    Ok((world, session_id))
}

fn prompts_of(world: &AcpcWorld) -> Vec<Value> {
    read_jsonl(&world.path("recovery-records.jsonl"))
        .into_iter()
        .filter(|row| row["kind"] == "prompt")
        .collect()
}

#[tokio::test]
async fn a_conversation_goes_on_when_its_harness_cannot_load_it() -> anyhow::Result<()> {
    let (world, session_id) = conversation_the_harness_cannot_load().await?;
    let resumed = world
        .run(&["--resume", &session_id, "--prompt", "second"], 15)
        .await;
    assert!(resumed.success(), "{}", resumed.stderr);
    assert!(resumed.stdout.ends_with("answer:second"), "{resumed:?}");
    assert_eq!(resumed.session_id().as_deref(), Some(session_id.as_str()));
    world.assert_clean_fixture();
    let prompts = prompts_of(&world);
    let handed_over = prompts[1]["text"].as_str().context("missing prompt")?;
    assert!(handed_over.contains("answer:first"), "{prompts:?}");
    Ok(())
}

#[tokio::test]
async fn the_desktop_host_opens_a_conversation_its_harness_cannot_load() -> anyhow::Result<()> {
    let (world, session_id) = conversation_the_harness_cannot_load().await?;
    let (_host, client, _) = launch_host(&world, true).await?;
    let resumed = client
        .post_json(&format!("/api/sessions/{session_id}/resume"), json!({}))
        .await?;
    assert_eq!(resumed.status, 201, "{resumed:?}");
    let handed_over = prompts_of(&world);
    assert!(
        handed_over
            .iter()
            .any(|prompt| prompt["text"].to_string().contains("answer:first")),
        "{handed_over:?}"
    );
    Ok(())
}
