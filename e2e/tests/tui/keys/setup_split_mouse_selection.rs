use super::support::*;

pub fn display_col(line: &str, marker: &str) -> Option<u16> {
    let byte = line.find(marker)?;
    Some(line[..byte].width() as u16 + 1)
}

#[tokio::test]
async fn setup_split_mouse_selection() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "+ Add custom harness", 5).await?;
    wait_screen_clear(&pty, &["Loading clients"], 5).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let (_, header) = lines
        .iter()
        .enumerate()
        .find(|(_, line)| {
            line.contains("Configured") && line.contains("ACP Registry") && line.contains("│")
        })
        .map(|(row, line)| (row, *line))
        .expect("connect split header");
    let divider_col = display_col(header, "│").expect("connect divider column");
    let add_row_zero = lines
        .iter()
        .position(|line| line.contains("+ Add custom harness"))
        .expect("add harness row");
    let add_row = add_row_zero as u16 + 1;
    let add_col =
        display_col(lines[add_row_zero], "+ Add custom harness").expect("add harness column");
    let previous = pty.clipboard_decoded().len();
    pty.write(&mouse_drag_rows(
        add_col,
        add_row,
        divider_col + 14,
        add_row + 3,
    ))?;
    let copied = pty.wait_for_clipboard(previous).await?;
    assert!(
        copied.contains("+ Add custom harness") && copied.contains("Sync"),
        "connect split copy missing configured pane rows: {copied:?}\n{}",
        pty.screen_text()
    );
    assert!(
        !copied.contains("Not synced") && !copied.contains("Filter (/)") && !copied.contains("│"),
        "connect split copy leaked the divider or right pane: {copied:?}\n{}",
        pty.screen_text()
    );
    exit_success(pty, "connect split selection TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
