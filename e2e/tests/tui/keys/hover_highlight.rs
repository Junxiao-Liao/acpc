use super::support::*;

pub fn terminal_nonzero(value: u16) -> NonZero<u16> {
    NonZero::new(value.max(1)).expect("terminal dimension")
}

#[tokio::test]
async fn hover_highlight() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("detail test".into()),
        ack: None,
        steps: vec![
            Step::Update {
                update: json!({
                    "sessionUpdate": "agent_thought_chunk",
                    "messageId": "detail-thought",
                    "content": {"type": "text", "text": "thinking deeply about the detail test"},
                }),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "detail-tool-1",
                    "title": "run shell",
                    "status": "completed",
                    "rawInput": {"command": "echo detail-output"},
                    "rawOutput": {"output": "detail-output-visible-only-in-full-mode"},
                }),
            },
            text("detail done"),
            finish(),
        ],
    }];
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "detail test").await?;
    wait_screen(&pty, "detail done", 8).await?;
    settle(300).await;
    let row_zero = pty
        .screen_text()
        .lines()
        .position(|line| line.contains("▸ Thought"))
        .expect("thinking fold row before hover");
    pty.write(&mouse_move(12, row_zero as u16 + 1))?;
    settle(350).await;

    let capture = pty.captured_output();
    let mut parser = vt100::Parser::new(terminal_nonzero(ROWS), terminal_nonzero(COLS), 0);
    parser.process(&capture);
    let screen = parser.screen();
    let contents = screen.contents();
    let lines: Vec<&str> = contents.lines().collect();
    let line = lines.get(row_zero).copied().unwrap_or_default();
    let chars: Vec<char> = line.chars().collect();
    let content_width = chars.len().saturating_sub(1).max(1);
    let visible: Vec<usize> = chars
        .iter()
        .take(content_width)
        .enumerate()
        .filter_map(|(index, ch)| (!ch.is_whitespace()).then_some(index))
        .collect();
    assert!(
        !visible.is_empty(),
        "thought fold row became blank after hover: {line:?}\n{contents}"
    );
    let first = visible[0];
    let last = visible[visible.len() - 1];
    let expected = vt100::Color::Idx(238);
    let mut missing = Vec::new();
    for col in first..=last {
        let bg = screen
            .cell(row_zero as u16, col as u16)
            .map(|cell| cell.bgcolor());
        if bg != Some(expected) {
            missing.push((col, bg));
        }
    }
    assert!(
        missing.is_empty(),
        "hover highlight is chopped or missing inside columns {first}..={last}: {:?}\n{line:?}\n{contents}",
        missing.iter().take(12).collect::<Vec<_>>()
    );
    for col in (last + 1)..content_width {
        let bg = screen
            .cell(row_zero as u16, col as u16)
            .map(|cell| cell.bgcolor());
        assert_ne!(
            bg,
            Some(expected),
            "hover highlight spilled past the end of the content span at column {last}: {line:?}"
        );
    }

    let final_screen = pty.screen_text();
    exit_success(pty, "hover highlight TUI").await?;
    assert!(
        final_screen.contains("detail done"),
        "detail output missing:\n{final_screen}"
    );
    assert!(
        final_screen.contains("▸ Thought") && !final_screen.contains("[+ expand]"),
        "committed thought header did not use clean disclosure chrome:\n{final_screen}"
    );
    world.assert_clean_fixture();
    Ok(())
}
