use super::support::*;

#[tokio::test]
async fn cancelling_a_model_probe_stops_the_picker_from_loading() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = generic_echo_scenario(&world);
    scenario.open_delay_ms = 20_000;
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Model", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Probing 'main'...", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["Probing 'main'...", "Loading"], 5).await?;
    assert_screen(&pty, "Lead Tier Model (main)");
    exit_success(pty, "model picker cancel TUI").await?;
    Ok(())
}
