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
    wait_screen(&pty, "Loading models of main", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    assert_screen(&pty, "Lead model · main");
    exit_success(pty, "model picker cancel TUI").await?;
    Ok(())
}

#[tokio::test]
async fn a_narrow_terminal_shows_the_whole_name_of_the_selected_model() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = generic_echo_scenario(&world);
    let long_id = "provider/a-very-long-organisation-name/a-reasoning-model-2026-12-01-extended";
    if let Some(model) = scenario.controls.models.last_mut() {
        model.id = long_id.to_owned();
        model.name = "A Reasoning Model With A Rather Long Name For A Narrow Terminal".to_owned();
    }
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, None)?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    focus_row_down(&pty, "Model", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Lead model · main", 5).await?;
    wait_screen(&pty, "A Reasoning Model", 10).await?;
    let text_without_breaks = || {
        let screen = pty.screen_text();
        screen.replace(['│', '┃', ' ', '\n'], "")
    };
    anyhow::ensure!(
        !text_without_breaks().contains(long_id),
        "{}",
        pty.screen_text()
    );
    pty.write(END)?;
    wait_screen(&pty, "▸   A Reasoning Model", 5).await?;
    let selected = text_without_breaks();
    for whole in [
        "AReasoningModelWithARatherLongNameForANarrowTerminal",
        long_id,
    ] {
        anyhow::ensure!(selected.contains(whole), "{whole}\n{}", pty.screen_text());
    }
    exit_success(pty, "narrow model picker TUI").await?;
    Ok(())
}

#[tokio::test]
async fn a_typed_model_id_can_be_chosen_as_it_was_typed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    focus_row_down(&pty, "Model", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Lead model · main", 5).await?;
    wait_screen(&pty, "model-alpha", 10).await?;
    pty.write_str("model-alph")?;
    wait_screen(&pty, "model-alph  as typed", 5).await?;
    focus_row_down(&pty, "model-alph  as typed", 8).await?;
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["Lead model"], 5).await?;
    let screen = pty.screen_text();
    let row = screen.lines().find(|line| line.contains('▸'));
    let words: Vec<&str> = row.unwrap_or_default().split_whitespace().collect();
    anyhow::ensure!(words.contains(&"model-alph"), "{screen}");
    exit_success(pty, "typed model TUI").await?;
    Ok(())
}
