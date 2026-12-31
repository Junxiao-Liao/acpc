use acpc_e2e::tui_support::click_text;

use super::support::*;

#[tokio::test]
async fn clicking_a_welcome_command_runs_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    for (command, opened) in [("/help", "acpc › Help"), ("/tiers", TIERS_SCREEN)] {
        wait_screen(&pty, command, 5).await?;
        click_text(&pty, command)?;
        wait_screen(&pty, opened, 5).await?;
        pty.write(ESC)?;
        wait_screen_clear(&pty, &[opened], 5).await?;
    }
    exit_success(pty, "welcome commands TUI").await?;
    Ok(())
}
