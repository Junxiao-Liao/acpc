use super::support::*;

#[tokio::test]
async fn keys_typed_while_the_terminal_is_resized_are_read_at_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &pty_mock_scenario(&world.fixture_log));
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    let mut typed = String::new();
    for (round, letter) in ('a'..='z').chain('a'..='z').enumerate() {
        typed.push(letter);
        pty.resize(if round % 2 == 0 { COLS - 1 } else { COLS }, ROWS)?;
        pty.write_str(&letter.to_string())?;
        wait_screen(&pty, &format!("▸ {typed}"), 5).await?;
    }

    exit_success(pty, "typing while resizing TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
