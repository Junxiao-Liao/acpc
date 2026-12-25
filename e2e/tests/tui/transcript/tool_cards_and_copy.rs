use super::support::*;

const ROWS_FOR_EXPANDED_CARDS: u16 = 44;

fn tool_copy_scenario(world: &AcpcWorld) -> Scenario {
    let command = "cargo test COPY_TOOL_COMMAND -- --exact";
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
                    "rawInput": {"command": command, "shell": "sh"},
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
                    "rawInput": {"path": "src/copy.rs"},
                    "content": [
                        {
                            "type": "diff",
                            "path": "src/copy.rs",
                            "oldText": "COPY_DIFF_OLD",
                            "newText": "COPY_DIFF_NEW",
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

fn assert_copied_transcript_is_complete(copied: &str, hidden_output: &str) {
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
        copied.contains(hidden_output),
        "copied transcript dropped the expanded hidden output line {hidden_output:?}:\n{copied}"
    );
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
    let command_line = screen
        .lines()
        .find(|line| line.contains("COPY_TOOL_COMMAND"))
        .unwrap_or_else(|| panic!("exact tool command header missing:\n{screen}"));
    assert!(
        command_line.contains('✓')
            && command_line.contains("$ cargo test COPY_TOOL_COMMAND -- --exact")
            && command_line.contains("exit 0"),
        "tool header did not render the exact command and exit status: {command_line:?}\n{screen}"
    );
    assert!(
        screen.contains("COPY_TOOL_OUTPUT_01"),
        "concise tool card omitted its bounded output preview:\n{screen}"
    );
    assert!(
        screen.lines().any(|line| {
            line.contains('▸') && line.contains('+') && line.contains("more lines")
        }),
        "concise tool card omitted its expansion affordance:\n{screen}"
    );
    assert!(
        screen.contains("src/copy.rs")
            && screen.contains("COPY_DIFF_OLD")
            && screen.contains("COPY_DIFF_NEW"),
        "concise edit card omitted its diff preview:\n{screen}"
    );
    let hidden_output = (1..=8)
        .map(|index| format!("COPY_TOOL_OUTPUT_{index:02}"))
        .find(|needle| !screen.contains(needle))
        .unwrap_or_else(|| panic!("tool output was not bounded in concise mode:\n{screen}"));

    let expand_row = screen_row(&screen, "more lines")?;
    pty.write(&mouse_click(4, expand_row))?;
    wait_screen(&pty, &hidden_output, 4).await?;
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &[hidden_output.as_str()], 3).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, &hidden_output, 4).await?;

    let screen = pty.screen_text();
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
    assert_copied_transcript_is_complete(&copied, &hidden_output);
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

    let expand_row = screen_row(&pty.screen_text(), "more lines")?;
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
