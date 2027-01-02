use super::hover_highlight::terminal_nonzero;
use super::support::*;

fn cells(screen: &vt100::Screen, row: u16) -> impl Iterator<Item = &vt100::Cell> {
    (0..COLS).filter_map(move |col| screen.cell(row, col))
}

fn reversed_text(screen: &vt100::Screen) -> Vec<String> {
    (0..ROWS)
        .map(|row| {
            cells(screen, row)
                .filter(|cell| cell.inverse())
                .map(vt100::Cell::contents)
                .collect::<String>()
        })
        .filter(|text| !text.is_empty())
        .collect()
}

#[tokio::test]
async fn the_selected_value_is_marked_without_colors() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &pty_mock_scenario(&world.fixture_log)).await?;
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[("NO_COLOR".into(), "1".into())],
        &world.workspace,
        COLS,
        ROWS,
    )?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, "1-tier", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;

    let mut parser = vt100::Parser::new(terminal_nonzero(ROWS), terminal_nonzero(COLS), 0);
    parser.process(&pty.captured_output());
    let screen = parser.screen();
    assert_eq!(
        reversed_text(screen),
        [" Tiers ", "‹1-tier (Lead)›"],
        "{}",
        screen.contents()
    );
    let colored = (0..ROWS).flat_map(|row| cells(screen, row)).any(|cell| {
        cell.fgcolor() != vt100::Color::Default || cell.bgcolor() != vt100::Color::Default
    });
    assert!(!colored, "colors were written although NO_COLOR is set");
    exit_success(pty, "TUI without colors").await?;
    world.assert_clean_fixture();
    Ok(())
}
