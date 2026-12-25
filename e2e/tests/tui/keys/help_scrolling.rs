use super::support::*;

const PAGE_DOWN: &[u8] = b"\x1b[6~";
const SHORT_ROWS: u16 = 20;

#[tokio::test]
async fn help_scrolls_back_at_once_after_reaching_the_end() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, SHORT_ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/help").await?;
    wait_screen(&pty, "/connect", 5).await?;
    for _ in 0..8 {
        pty.write(PAGE_DOWN)?;
        settle(60).await;
    }
    wait_screen(&pty, "Ctrl+C", 5).await?;
    pty.write(UP)?;
    wait_screen_clear(&pty, &["Ctrl+C"], 3).await?;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    exit_success(pty, "help scrolling TUI").await?;
    Ok(())
}
