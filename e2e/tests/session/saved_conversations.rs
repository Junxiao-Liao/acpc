use acpc_e2e::acpc_world::{AcpcWorld, session_notices};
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
    assert!(resumed.stdout.ends_with("second"), "{resumed:?}");
    assert_eq!(resumed.session_id().as_deref(), Some(session_id.as_str()));
    world.assert_clean_fixture();
    let prompts = prompts_of(&world);
    let handed_over = prompts[1]["text"].as_str().context("missing prompt")?;
    assert!(handed_over.contains("answer:first"), "{prompts:?}");
    let events = world.replay_events(&session_id, None).await;
    let notice = "forgetful no longer has this conversation and continues from the saved history";
    assert!(session_notices(&events).contains(&notice), "{events:?}");
    assert!(events.iter().all(|row| row["kind"] != "handoff_compiled"));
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
    assert_eq!(prompts_of(&world).len(), 1, "resuming sent something");
    let sent = client
        .post_json(
            &format!("/api/sessions/{session_id}/prompts"),
            json!({"text":"second"}),
        )
        .await?;
    assert!((200..300).contains(&sent.status), "{sent:?}");
    let mut handed_over = prompts_of(&world);
    for _ in 0..100 {
        if handed_over.len() > 1 {
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        handed_over = prompts_of(&world);
    }
    assert!(
        handed_over
            .iter()
            .any(|prompt| prompt["text"].to_string().contains("answer:first")),
        "{handed_over:?}"
    );
    Ok(())
}

async fn replace_harness(world: &AcpcWorld) {
    let scenario = recovery_scenario(world, FakeVersion::V1);
    world.seed_fake_harness("other", &scenario);
    let removed = world.run(&["harness", "remove", "forgetful"], 10).await;
    assert!(removed.success(), "{removed:?}");
}

const OTHER_HARNESS: &str = "forgetful is no longer set up. other continues from the saved history";

#[tokio::test]
async fn the_lead_harness_continues_for_one_that_was_removed() -> anyhow::Result<()> {
    let (world, session_id) = conversation_the_harness_cannot_load().await?;
    replace_harness(&world).await;
    let resumed = world
        .run(&["--resume", &session_id, "--prompt", "second"], 15)
        .await;
    assert!(resumed.success(), "{}", resumed.stderr);
    assert!(resumed.stdout.ends_with("second"), "{resumed:?}");
    assert!(resumed.stderr.contains(OTHER_HARNESS), "{resumed:?}");
    let binding = last_binding(&world, &session_id).await;
    assert_eq!(binding["harness_id"], "other");
    Ok(())
}

#[tokio::test]
async fn the_desktop_host_continues_in_another_harness_and_folder() -> anyhow::Result<()> {
    let (world, session_id) = conversation_the_harness_cannot_load().await?;
    let project = world.workspace.join("project");
    std::fs::create_dir(&project)?;
    let project = dunce::canonicalize(&project)?.display().to_string();
    let asked = ["--resume", &session_id, "--prompt", "second"];
    let moved = world
        .run(&[&asked[..], &["--cwd", &project]].concat(), 15)
        .await;
    assert!(moved.success(), "{moved:?}");
    std::fs::remove_dir(&project)?;
    replace_harness(&world).await;
    let (_host, client, _) = launch_host(&world, true).await?;
    let resumed = client
        .post_json(&format!("/api/sessions/{session_id}/resume"), json!({}))
        .await?;
    assert_eq!(resumed.status, 201, "{resumed:?}");
    let events = client.events(&session_id, Some(0)).await?;
    let events = events.body.as_array().context("events")?.clone();
    let folder = dunce::canonicalize(&world.workspace)?.display().to_string();
    let notices = session_notices(&events);
    let expected =
        format!("Continues in {folder} from the saved history. It was in {project} before");
    assert_eq!(
        notices[notices.len() - 2..],
        [expected.as_str(), OTHER_HARNESS]
    );
    Ok(())
}

async fn last_binding(world: &AcpcWorld, session_id: &str) -> Value {
    let events = world.replay_events(session_id, None).await;
    let bound = events.iter().rfind(|row| row["kind"] == "harness_bound");
    bound.expect("harness binding").clone()
}

#[tokio::test]
async fn a_conversation_continues_in_the_moved_folder() -> anyhow::Result<()> {
    let (world, session_id) = conversation_the_harness_cannot_load().await?;
    let previous = dunce::canonicalize(&world.workspace)?.display().to_string();
    let moved = world.path("moved");
    std::fs::rename(&world.workspace, &moved)?;
    let folder = dunce::canonicalize(&moved)?.display().to_string();
    let asked = ["--resume", &session_id, "--prompt", "second"];
    let refused = world.run_in(&asked, &moved, 15).await;
    assert!(!refused.success(), "{refused:?}");
    let command = format!(
        "the folder {previous} is gone; continue in another one with: acpc -r {session_id} -C <folder>"
    );
    assert!(refused.stderr.contains(&command), "{refused:?}");
    let continued = world
        .run_in(&[&asked[..], &["--cwd", &folder]].concat(), &moved, 15)
        .await;
    assert!(continued.success(), "{continued:?}");
    let notice =
        format!("Continues in {folder} from the saved history. It was in {previous} before");
    assert!(continued.stderr.contains(&notice), "{continued:?}");
    assert_eq!(last_binding(&world, &session_id).await["cwd"], folder);
    let latest = world
        .run_in(&["--continue", "--prompt", "third"], &moved, 15)
        .await;
    assert!(latest.success(), "{latest:?}");
    assert_eq!(latest.session_id().as_deref(), Some(session_id.as_str()));
    let events = world.replay_events(&session_id, None).await;
    assert!(
        session_notices(&events).contains(&notice.as_str()),
        "{events:?}"
    );
    let listed = world.run_in(&["sessions"], &moved, 15).await;
    assert!(listed.stdout.contains(&folder), "{listed:?}");
    assert!(!listed.stdout.contains(&previous), "{listed:?}");
    Ok(())
}
