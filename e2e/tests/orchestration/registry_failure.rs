use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, finish, text};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario};
use acpc_e2e::process::CliSession;

async fn rename_table(world: &AcpcWorld, from: &str, to: &str) -> anyhow::Result<()> {
    db::connect(&world.data_dir)
        .await?
        .execute(&format!("ALTER TABLE {from} RENAME TO {to}"), ())
        .await?;
    Ok(())
}

#[tokio::test]
async fn plain_turn_is_recorded_as_failed_when_the_registry_cannot_be_read() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.pid_file = Some(world.pid_file.display().to_string());
    lead.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("never reached"), finish()],
    }];
    let (worker, worker_log, _) = orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let mut command = world.command();
    command.current_dir(&world.workspace).args([
        "--plain",
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--allow-automated-workers",
    ]);
    let mut session = CliSession::spawn_command(command)?;
    let id = session.wait_session_id(10).await?;
    rename_table(&world, "harness_args", "harness_args_unavailable").await?;
    session.send_line("hello").await?;
    session.wait_stderr("Error: ", 1, 10).await?;
    let outcome = session.wait_exit(10).await?;
    rename_table(&world, "harness_args_unavailable", "harness_args").await?;
    assert!(
        !outcome.success(),
        "a session that lost its registry ended successfully: {}",
        outcome.stderr
    );
    let events = world.replay_events(&id.to_string(), None).await;
    let turn = events
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .filter(|kind| kind.starts_with("prompt_"))
        .collect::<Vec<_>>();
    assert_eq!(
        turn,
        ["prompt_queued", "prompt_submitted", "prompt_failed"],
        "the submitted turn has no recorded end: {events:?}"
    );
    assert!(world.harness_closed(), "the lead harness was left running");
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}
