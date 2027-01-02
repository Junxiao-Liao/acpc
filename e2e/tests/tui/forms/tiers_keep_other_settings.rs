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
    send_and_wait_for_the_end(&pty, "hello", "echo(model-alpha): hello").await?;
    wait_screen(&pty, "Agent", 5).await?;
    let limited = world
        .run(&["config", "storage", "--max-sessions", "1000"], 15)
        .await;
    assert!(limited.success(), "{}", limited.stderr);

    pty.write_str("/tiers\r")?;
    wait_screen(&pty, "1-tier (Lead)", 5).await?;
    press_and_wait_for_text(&pty, RIGHT, "‹2-tier").await?;
    pty.write(b"\x1b")?;
    wait_screen(&pty, COMPOSER, 5).await?;
    let saved = wait_until("the saved tier edit", async || {
        let store = db::open_store(&world.data_dir).await?;
        let settings = store.load_settings().await?;
        anyhow::ensure!(
            settings.tier_mode == TierMode::TwoTier,
            "the tier edit was not saved: {:?}",
            settings.tier_mode
        );
        Ok(settings)
    })
    .await?;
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
