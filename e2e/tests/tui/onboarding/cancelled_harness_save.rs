use acpc_e2e::db_fixtures::open_store;

use super::support::*;

#[tokio::test]
async fn cancelling_a_harness_save_keeps_the_form_and_saves_nothing() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let agent = world.workspace.join("slow-acp");
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &agent)?;
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.open_delay_ms = 20_000;
    let pty = spawn_tui(&world, &[("ACPC_FAKE_SCENARIO".into(), scenario.to_json())])?;
    wait_screen(&pty, "+ Add custom harness", 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Command", 5).await?;
    pty.write_str(&agent.display().to_string())?;
    settle(300).await;
    for _ in 0..5 {
        pty.write(DOWN)?;
        settle(100).await;
    }
    pty.write(ENTER)?;
    wait_screen(&pty, "Detecting & saving 'slow-acp'", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Cancelled: Detecting & saving 'slow-acp'", 5).await?;
    settle(1500).await;
    assert_screen(&pty, "Command");
    assert_screen_absent(&pty, "Saved 'slow-acp'");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());

    let harnesses = open_store(&world.data_dir).await?.list_harnesses().await?;
    assert!(
        harnesses.is_empty(),
        "a cancelled save still stored a harness: {:?}",
        harnesses.keys()
    );
    Ok(())
}
