use super::support::*;
use acpc_core::TierMode;
use acpc_e2e::db_fixtures as db;

#[tokio::test]
async fn applying_tiers_keeps_the_saved_mode_and_history_limits() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = base_scenario(&world);
    scenario.controls.modes = [("auto", "Agent"), ("full-access", "Full Access")]
        .into_iter()
        .map(|(value, name)| FakeOptionSpec {
            value: value.into(),
            name: name.into(),
            description: None,
            group: None,
        })
        .collect();
    scenario.controls.current_mode = "auto".into();
    scenario.prompts = vec![echo_script()];
    world.seed_fake_harness("main", &scenario);
    world.seed_fake_harness_as("worker", &base_scenario(&world), false);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("hello\r")?;
    wait_screen(&pty, "echo(model-alpha): hello", 10).await?;
    wait_screen(&pty, COMPOSER, 5).await?;
    wait_screen(&pty, "mode:Agent", 5).await?;
    let limited = world
        .run(&["config", "storage", "--max-sessions", "1000"], 15)
        .await;
    assert!(limited.success(), "{}", limited.stderr);

    pty.write_str("/tiers\r")?;
    wait_screen(&pty, "1-tier (Lead)", 5).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "2-tier", 5).await?;
    settle(300).await;
    pty.write(b"\x1b")?;
    wait_screen(&pty, COMPOSER, 5).await?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let saved = loop {
        let settings = db::open_store(&world.data_dir)
            .await?
            .load_settings()
            .await?;
        if settings.tier_mode == TierMode::TwoTier || std::time::Instant::now() >= deadline {
            break settings;
        }
        settle(100).await;
    };
    assert_eq!(
        saved.tier_mode,
        TierMode::TwoTier,
        "the tier edit was not saved"
    );
    assert_eq!(
        saved.storage.max_sessions, 1000,
        "applying tiers undid the history limit"
    );
    assert_eq!(
        saved.approval_mode, "manual",
        "applying tiers replaced the chosen approval mode with a harness fallback"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "tiers TUI exited with {:?}",
        outcome.status
    );
    world.assert_clean_fixture();
    Ok(())
}
