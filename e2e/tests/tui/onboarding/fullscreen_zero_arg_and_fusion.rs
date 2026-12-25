use super::support::*;

#[tokio::test]
async fn fullscreen_zero_arg_and_fusion() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;

    wait_screen(&pty, "Type a message", 20).await?;
    pty.write_str("hello tui\r")?;
    wait_screen(&pty, "echo(model-alpha): hello tui", 15).await?;

    pty.write_str("/tiers\r")?;
    wait_screen(&pty, TIERS_SCREEN, 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    assert_screen(&pty, "1-tier (Solo)");
    assert_screen(&pty, "2-tier (Lead + Workers)");

    pty.write(RIGHT)?;
    settle(250).await;
    assert_screen(&pty, "Worker");
    assert_screen_absent(&pty, "[Save]");
    assert_screen_absent(&pty, "Discard unsaved changes?");
    pty.write(LEFT)?;

    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    assert_screen_absent(&pty, "Discard unsaved changes?");

    pty.write_str("/harnesses\r")?;
    wait_screen(&pty, "Configured", 5).await?;
    assert_screen(&pty, "ACP Registry");
    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, COMPOSER, 5).await?;

    pty.write_str("/model\r")?;
    wait_screen(&pty, TIERS_SCREEN, 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    focus_row_down(&pty, "Model", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Tier Model", 5).await?;
    assert_screen(&pty, "Alpha Fast");
    assert_screen(&pty, "Beta Deep");

    pty.write(ESC)?;
    settle(300).await;
    close_overlay_with_esc(&pty, TIERS_SCREEN).await?;
    wait_screen(&pty, COMPOSER, 5).await?;

    pty.write_str("/help\r")?;
    wait_screen(&pty, "Commands", 5).await?;
    pty.write(ESC)?;
    settle(200).await;

    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "fullscreen TUI exited with {:?}",
        outcome.status
    );

    let out = acpc_e2e::tui_support::plain_text(&outcome.output);
    assert!(
        out.contains("echo(model-alpha)") && out.contains("hello tui"),
        "missing echoed response"
    );
    assert!(
        out.contains("1-tier (Solo)") && out.contains("2-tier (Lead + Workers)"),
        "missing /tiers mode row"
    );
    assert!(
        out.contains("Configured") && out.contains("ACP Registry"),
        "missing /connect panes"
    );
    assert!(
        out.contains("Alpha Fast") && out.contains("Beta Deep"),
        "missing model picker rows"
    );
    assert!(
        !out.contains("local ACP meta-harness") && !out.contains("Quick actions"),
        "hype wording still rendered"
    );
    Ok(())
}
