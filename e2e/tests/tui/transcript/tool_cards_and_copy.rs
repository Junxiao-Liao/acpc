use super::support::*;

const ROWS_FOR_EXPANDED_CARDS: u16 = 44;

fn file_with(changed: &str) -> String {
    let rows = |start: usize| (start..start + 9).map(|row| format!("row {row}\n"));
    std::iter::once(format!("{changed}_TOP\n"))
        .chain(rows(1))
        .chain([format!("{changed}\n")])
        .chain(rows(11))
        .collect()
}

fn tool_copy_scenario(world: &AcpcWorld) -> Scenario {
    let command = "bash -lc 'cargo test COPY_TOOL_COMMAND -- --exact'";
    let output = (1..=8)
        .map(|index| format!("COPY_TOOL_OUTPUT_{index:02} out-end-{index:02}"))
        .collect::<Vec<_>>()
        .join("\n");
    let markdown = format!(
        "WRAP_COPY_ALPHA {} WRAP_COPY_OMEGA wrap-end",
        "wrap filler token ".repeat(12)
    );
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("tool card fixture".into()),
        ack: None,
        steps: vec![
            Step::Update {
                update: json!({
                    "sessionUpdate": "agent_thought_chunk",
                    "messageId": "copy-thought",
                    "content": {"type": "text", "text": "COPY_THOUGHT_ALPHA copy-end-alpha"},
                }),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "copy-shell-tool",
                    "title": "run shell",
                    "kind": "execute",
                    "status": "running",
                    "rawInput": {"command": command, "shell": "sh", "timeout_secs": 90},
                }),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate": "tool_call_update",
                    "toolCallId": "copy-shell-tool",
                    "status": "completed",
                    "content": [
                        {"type": "content", "content": {"type": "text", "text": output}},
                    ],
                    "rawOutput": {"exitCode": 0},
                }),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "copy-edit-tool",
                    "title": "edit file",
                    "kind": "edit",
                    "status": "completed",
                    "rawInput": {
                        "path": "src/copy.rs",
                        "old_string": "COPY_DIFF_OLD",
                        "new_string": "COPY_DIFF_NEW",
                    },
                    "content": [
                        {
                            "type": "diff",
                            "path": "src/copy.rs",
                            "oldText": file_with("COPY_DIFF_OLD"),
                            "newText": file_with("COPY_DIFF_NEW"),
                        },
                    ],
                }),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate": "agent_thought_chunk",
                    "messageId": "copy-collapsed-thought",
                    "content": {"type": "text", "text": "COPY_THOUGHT_COLLAPSED_BODY"},
                }),
            },
            text(markdown),
            finish(),
        ],
    }];
    scenario
}

fn assert_copied_transcript_is_complete(copied: &str) {
    assert!(
        copied.matches("Thought").count() >= 2 && copied.contains("(1 line)"),
        "copy dropped an expanded or collapsed thought header:\n{copied}"
    );
    assert!(
        !copied.contains("COPY_THOUGHT_COLLAPSED_BODY"),
        "copy leaked hidden collapsed thought body:\n{copied}"
    );
    let mut last_position = 0usize;
    for needle in [
        "Thought",
        "COPY_THOUGHT_ALPHA",
        "copy-end-alpha",
        "COPY_TOOL_COMMAND",
        "COPY_TOOL_OUTPUT_01",
        "out-end-01",
        "COPY_DIFF_OLD",
        "COPY_DIFF_NEW",
        "WRAP_COPY_ALPHA",
        "WRAP_COPY_OMEGA",
        "wrap-end",
    ] {
        let position = copied
            .find(needle)
            .unwrap_or_else(|| panic!("copied transcript dropped {needle:?}:\n{copied}"));
        assert!(
            position >= last_position,
            "copied transcript order regressed at {needle:?}:\n{copied}"
        );
        last_position = position;
    }
    assert!(
        copied.matches('\n').count() >= 8,
        "multi-line drag collapsed or dropped transcript rows:\n{copied}"
    );
}

#[tokio::test]
async fn tool_cards_show_exact_details_expand_and_copy_complete_lines() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = tool_copy_scenario(&world);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui_with_rows(&world, ROWS_FOR_EXPANDED_CARDS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "tool card fixture").await?;
    wait_screen(&pty, "WRAP_COPY_OMEGA", 8).await?;
    settle(400).await;

    let screen = pty.screen_text();
    for (heading, result) in [
        ("$ cargo test COPY_TOOL_COMMAND -- --exact", "8 lines"),
        ("edit file src/copy.rs", "+2 −2"),
    ] {
        let row = screen
            .lines()
            .find(|line| line.contains(heading))
            .unwrap_or_else(|| panic!("{heading:?} is missing:\n{screen}"));
        assert_eq!(row.trim(), format!("✓ {heading}  {result}"), "{screen}");
    }
    for hidden in ["COPY_TOOL_OUTPUT", "COPY_DIFF", "more lines", "bash -lc"] {
        assert!(!screen.contains(hidden), "{hidden:?} is shown:\n{screen}");
    }

    let command_row = screen_row(&screen, "COPY_TOOL_COMMAND")?;
    pty.write(&mouse_click(4, command_row))?;
    wait_screen(&pty, "COPY_TOOL_OUTPUT_08", 4).await?;
    assert_screen(&pty, "$ bash -lc 'cargo test COPY_TOOL_COMMAND -- --exact'");
    assert_screen(&pty, "timeout_secs: 90");
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &["COPY_TOOL_OUTPUT_08"], 3).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "COPY_TOOL_OUTPUT_08", 4).await?;
    pty.write(DOWN)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "+ COPY_DIFF_NEW", 4).await?;
    let screen = pty.screen_text();
    for shown in [
        "- COPY_DIFF_OLD_TOP",
        "… (3 lines unchanged)",
        "- COPY_DIFF_OLD",
        "+ COPY_DIFF_NEW",
    ] {
        assert!(screen.contains(shown), "{shown:?} is missing:\n{screen}");
    }
    for hidden in ["old_string", "row 5", "row 18", "diff src/copy.rs"] {
        assert!(!screen.contains(hidden), "{hidden:?} is shown:\n{screen}");
    }

    let thought_row = screen_row(&screen, "▸ Thought")?;
    pty.write(&mouse_click(4, thought_row))?;
    wait_screen(&pty, "COPY_THOUGHT_ALPHA", 4).await?;
    settle(300).await;

    let screen = pty.screen_text();
    let start_row = screen_row(&screen, "▾ Thought")?;
    let end_row = screen_row(&screen, "wrap-end")?;
    assert!(
        end_row > start_row,
        "copy fixture did not span multiple transcript rows:\n{screen}"
    );
    let previous = pty.clipboard_decoded().len();
    pty.write(&mouse_drag_rows(1, start_row, COLS, end_row))?;
    let copied = pty.wait_for_clipboard(previous).await?;
    assert_copied_transcript_is_complete(&copied);
    exit_success(pty, "tool card transcript TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_prompt_pasted_after_clicking_a_tool_card_is_sent_with_enter() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = tool_copy_scenario(&world);
    scenario.prompts.push(PromptScript {
        expect_text: Some("pasted request".into()),
        ack: None,
        steps: vec![text("the pasted request arrived"), finish()],
    });
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui_with_rows(&world, ROWS_FOR_EXPANDED_CARDS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "tool card fixture").await?;
    wait_screen(&pty, "WRAP_COPY_OMEGA", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;

    let expand_row = screen_row(&pty.screen_text(), "COPY_TOOL_COMMAND")?;
    pty.write(&mouse_click(4, expand_row))?;
    wait_screen(&pty, "COPY_TOOL_OUTPUT_04", 4).await?;
    pty.write_str("\x1b[200~pasted request\x1b[201~")?;
    wait_screen(&pty, "▸ pasted request", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "the pasted request arrived", 8).await?;
    exit_success(pty, "paste after a click TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
