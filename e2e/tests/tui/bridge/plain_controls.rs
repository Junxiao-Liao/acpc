use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::db_fixtures;
use acpc_e2e::fake_acp_spec::{FakeVersion, finish};
use serde_json::json;

use super::plain_turns::{bridged_plain_session, script};

#[tokio::test]
async fn an_unknown_tier_never_changes_the_running_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut run, mut work) = bridged_plain_session(&world, Vec::new()).await?;
    for refused in [
        json!({"type":"set_model","model_id":"beta","tier":"wroker"}),
        json!({"type":"set_thought_level","thought_level":"high","tier":"wroker"}),
    ] {
        let reply = work.request(refused.clone()).await?;
        assert_eq!(reply["ok"], false, "{refused}: {reply}");
        assert_eq!(
            reply["payload"]["error"], "unknown tier; use lead, middle or worker",
            "{refused}"
        );
    }
    let lead = work
        .request(json!({"type":"set_model","model_id":"beta","tier":"lead"}))
        .await?;
    assert_eq!(lead["payload"]["model"], "beta", "{lead}");
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}

#[tokio::test]
async fn the_web_is_told_whether_its_mode_was_saved() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut run, mut work) = bridged_plain_session(&world, Vec::new()).await?;
    let saved = work
        .request(json!({"type":"set_mode","mode_id":"bypassPermissions"}))
        .await?;
    assert_eq!(saved["payload"]["persisted"], true, "{saved}");
    db_fixtures::connect(&world.data_dir)
        .await?
        .execute(
            "UPDATE local_settings SET tier_mode = 'from-a-newer-version'",
            (),
        )
        .await?;
    let unsaved = work
        .request(json!({"type":"set_mode","mode_id":"ask"}))
        .await?;
    assert_eq!(unsaved["ok"], true, "{unsaved}");
    assert_eq!(unsaved["payload"]["mode_id"], "ask", "{unsaved}");
    assert_eq!(unsaved["payload"]["persisted"], false, "{unsaved}");
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}

#[tokio::test]
async fn spaces_around_a_harness_name_do_not_turn_a_switch_into_a_failure() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut other = standard_scenario(&world, FakeVersion::V2);
    other.validate_prompt_shape = false;
    other.prompts = vec![script(vec![finish()])];
    world.seed_fake_harness_as("other", &other, false);
    let (mut run, mut work) = bridged_plain_session(&world, Vec::new()).await?;
    let switched = work
        .request(json!({"type":"switch_harness","harness":" other "}))
        .await?;
    assert_eq!(switched["ok"], true, "{switched}");
    assert_eq!(switched["payload"]["harness"], "other", "{switched}");
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}

#[tokio::test]
async fn the_web_is_told_why_a_harness_was_not_switched() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut run, mut work) = bridged_plain_session(&world, Vec::new()).await?;
    let refused = work
        .request(json!({"type":"switch_harness","harness":"missing"}))
        .await?;
    assert_eq!(refused["ok"], false, "{refused}");
    let reason = refused["payload"]["error"].as_str().unwrap_or_default();
    assert!(reason.contains("missing"), "{refused}");
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}

#[tokio::test]
async fn a_command_of_a_newer_server_is_refused_and_not_ignored() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut run, mut work) = bridged_plain_session(&world, Vec::new()).await?;
    let refused = work.request(json!({"type":"paint_the_wall"})).await?;
    assert_eq!(refused["ok"], false, "{refused}");
    assert_eq!(
        refused["payload"]["error"], "this acpc does not know the command; update it",
        "{refused}"
    );
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}
