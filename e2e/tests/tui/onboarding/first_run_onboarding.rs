use super::support::*;

#[tokio::test]
async fn first_run_onboarding() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mock = world.workspace.join("mock-acp");
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &mock)?;
    let scenario_json = pty_mock_scenario(&world.fixture_log).to_json();
    let pty = spawn_tui(&world, &[("ACPC_FAKE_SCENARIO".into(), scenario_json)])?;

    wait_screen(&pty, "+ Add custom harness", 10).await?;
    wait_screen(&pty, "Connect a harness", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    assert_screen_absent(&pty, "Quick Start");
    assert_screen_absent(&pty, "1 Harnesses");
    assert_screen_absent(&pty, "2 Tiers");
    assert_screen_absent(&pty, "3 Models");
    assert_screen(&pty, "ACP Registry");
    assert_screen(&pty, "Configured");

    pty.write(ENTER)?;
    wait_screen(&pty, "Command", 5).await?;
    assert_screen(&pty, "Enter next · Esc cancel");

    pty.write_str(&mock.display().to_string())?;
    acpc_e2e::tui_support::submit_add_harness_form(&pty).await?;
    wait_screen(&pty, "Saved mock-acp", 10).await?;
    wait_screen(&pty, "Configured (1)", 8).await?;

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

#[tokio::test]
async fn the_first_harness_answers_the_next_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mock = world.workspace.join("mock-acp");
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &mock)?;
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps: vec![text("hello from the new harness"), finish()],
    }];
    let pty = spawn_tui(&world, &[("ACPC_FAKE_SCENARIO".into(), scenario.to_json())])?;
    wait_screen(&pty, "+ Add custom harness", 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    add_harness_command(&pty, &mock.display().to_string(), "mock-acp").await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, "Type a message", 5).await?;
    pty.write_str("hello\r")?;
    wait_screen(&pty, "hello from the new harness", 10).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn a_command_that_does_not_exist_is_saved_with_a_warning() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "+ Add custom harness", 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    for command in ["codex-acpp", "no-such-agent --acp"] {
        for _ in 0..4 {
            pty.write(UP)?;
            settle(80).await;
        }
        pty.write(ENTER)?;
        wait_screen(&pty, "Enter next · Esc cancel", 5).await?;
        pty.write_str(command)?;
        acpc_e2e::tui_support::submit_add_harness_form(&pty).await?;
        let program = command.split(' ').next().unwrap_or_default();
        let warning = format!("Saved {program}, but the program {program} was not found");
        wait_screen(&pty, &warning, 8).await?;
    }
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    Ok(())
}
