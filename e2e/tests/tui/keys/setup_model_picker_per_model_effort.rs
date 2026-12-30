use acpc_e2e::tui_support::{END, HOME};

use super::support::*;

pub async fn wait_main_probe_cycle(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, "Loading models of main", 4).await?;
    wait_screen_clear(pty, &["Loading models"], 10).await
}

#[tokio::test]
async fn setup_model_picker_per_model_effort() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "default model", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Enter fold", 3).await?;
    focus_row_down(&pty, "Model", 2).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Default model · main", 5).await?;
    wait_screen(&pty, "Beta Deep", 10).await?;
    assert_screen(&pty, "Alpha Fast");
    assert_screen(&pty, "Beta Deep");
    assert_screen(&pty, "Orchestrator");
    pty.write(DOWN)?;
    settle(300).await;
    pty.write(DOWN)?;
    wait_main_probe_cycle(&pty).await?;
    wait_screen(&pty, "● Medium", 5).await?;
    for _ in 0..2 {
        pty.write(RIGHT)?;
        settle(80).await;
    }
    wait_screen(&pty, "● Xhigh", 3).await?;
    pty.write(DOWN)?;
    wait_main_probe_cycle(&pty).await?;
    wait_screen(&pty, "Effort  not adjustable", 4).await?;
    pty.write(UP)?;
    wait_screen(&pty, "● Xhigh", 3).await?;
    pty.write(ENTER)?;
    settle(400).await;
    let editing = pty.screen_text();
    assert!(
        !editing.contains("[Save]") && !editing.contains("Discard unsaved changes?"),
        "obsolete tiers save chrome rendered:\n{editing}"
    );
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    assert_screen_absent(&pty, "Discard unsaved changes?");
    exit_success(pty, "tiers model picker TUI").await?;

    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT default_model FROM harnesses WHERE harness_id = 'main'",
        )
        .await?,
        Some("model-beta".to_owned())
    );
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT thought_level FROM harness_model_effort WHERE harness_id = 'main' AND model_id = 'model-beta'",
        )
        .await?,
        Some("xhigh".to_owned())
    );
    assert_eq!(
        scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM harness_model_effort_options WHERE harness_id = 'main' AND model_id = 'model-beta'",
        )
        .await?,
        4
    );
    assert_eq!(
        scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM harness_model_effort_probes WHERE harness_id = 'main' AND model_id = 'model-orchestrator'",
        )
        .await?,
        1
    );
    assert_eq!(
        scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM harness_model_effort_options WHERE harness_id = 'main' AND model_id = 'model-orchestrator'",
        )
        .await?,
        0
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn model_picker_query_cursor_and_effort_row() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "default model", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Enter fold", 3).await?;
    focus_row_down(&pty, "Model", 2).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Default model · main", 5).await?;
    wait_screen(&pty, "Beta Deep", 10).await?;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(DOWN)?;
    wait_main_probe_cycle(&pty).await?;
    wait_screen(&pty, "● Medium", 5).await?;
    pty.write(UP)?;
    settle(80).await;
    pty.write(UP)?;
    settle(80).await;

    pty.write_str("model-bta")?;
    wait_screen(&pty, "model-bta", 5).await?;
    pty.write(LEFT)?;
    pty.write(LEFT)?;
    pty.write_str("e")?;
    wait_screen(&pty, "model-beta", 5).await?;
    wait_screen(&pty, "Beta Deep", 5).await?;
    wait_screen(&pty, "Enter select · ↑ effort · Esc close", 5).await?;

    pty.write(HOME)?;
    pty.write_str("z")?;
    wait_screen(&pty, "zmodel-beta", 5).await?;
    pty.write(&[0x7f])?;
    wait_screen(&pty, "model-beta", 5).await?;
    pty.write(END)?;
    pty.write_str(" ")?;
    pty.write(&[0x7f])?;
    wait_screen(&pty, "Beta Deep", 5).await?;
    wait_screen(&pty, "● Medium", 5).await?;

    pty.write(UP)?;
    wait_screen(&pty, "←→ effort · ↓ models · Enter select · Esc close", 5).await?;
    pty.write(RIGHT)?;
    settle(80).await;
    wait_screen(&pty, "● High", 5).await?;
    pty.write(DOWN)?;
    wait_screen(&pty, "Enter select · ↑ effort · Esc close", 5).await?;
    pty.write(ENTER)?;
    settle(400).await;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    exit_success(pty, "model picker query cursor TUI").await?;

    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT default_model FROM harnesses WHERE harness_id = 'main'",
        )
        .await?,
        Some("model-beta".to_owned())
    );
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT thought_level FROM harness_model_effort WHERE harness_id = 'main' AND model_id = 'model-beta'",
        )
        .await?,
        Some("high".to_owned())
    );
    world.assert_clean_fixture();
    Ok(())
}
