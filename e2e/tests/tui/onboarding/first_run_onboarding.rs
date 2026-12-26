use super::support::*;

#[tokio::test]
async fn first_run_onboarding() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mock = world.workspace.join("mock-acp");
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &mock)?;
    let scenario_json = pty_mock_scenario(&world.fixture_log).to_json();
    let pty = spawn_tui(&world, &[("ACPC_FAKE_SCENARIO".into(), scenario_json)])?;

    wait_screen(&pty, "+ Add custom harness", 10).await?;
    wait_screen(&pty, "Connect a Harness", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    assert_screen_absent(&pty, "Quick Start");
    assert_screen_absent(&pty, "1 Harnesses");
    assert_screen_absent(&pty, "2 Tiers");
    assert_screen_absent(&pty, "3 Models");
    assert_screen(&pty, "ACP Registry");
    assert_screen(&pty, "Configured");

    pty.write(ENTER)?;
    wait_screen(&pty, "Command", 5).await?;
    assert_screen(&pty, "Save");
    assert_screen(&pty, "Cancel");

    pty.write_str(&mock.display().to_string())?;
    settle(300).await;
    for _ in 0..5 {
        pty.write(DOWN)?;
        settle(100).await;
    }
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["Saving"], 10).await?;
    wait_screen(&pty, "model:default", 8).await?;

    pty.write(DOWN)?;
    settle(150).await;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    settle(1200).await;

    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, "mock-acp", 4).await?;
    let screen = pty.screen_text();
    let header = screen.lines().next().unwrap_or_default();
    anyhow::ensure!(
        header.trim_end().ends_with(" mock-acp"),
        "the connected harness is missing in the header:\n{screen}"
    );

    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "first-run connect flow exited with {:?}",
        outcome.status
    );
    let out = acpc_e2e::tui_support::plain_text(&outcome.output);
    assert!(
        !out.contains("Quick Start"),
        "legacy quick start text in output"
    );
    Ok(())
}
