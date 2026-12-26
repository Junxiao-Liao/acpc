use super::support::*;

pub fn question_bare_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "required": ["q_b", "q_a"],
        "properties": {
            "q_b": {
                "type": "string",
                "title": "Bee question?",
                "oneOf": [
                    {"const": "b1", "title": "Bee one"},
                    {"const": "b2", "title": "Bee two"},
                ],
            },
            "q_a": {
                "type": "string",
                "title": "Ay question?",
                "oneOf": [
                    {"const": "a1", "title": "Ay one"},
                    {"const": "a2", "title": "Ay two"},
                ],
            },
            "q_d": {
                "type": "string",
                "title": "Dee question?",
                "oneOf": [
                    {"const": "d1", "title": "Dee one"},
                    {"const": "d2", "title": "Dee two"},
                ],
            },
            "q_c": {
                "type": "string",
                "title": "Cee question?",
                "oneOf": [
                    {"const": "c1", "title": "Cee one"},
                    {"const": "c2", "title": "Cee two"},
                ],
            },
        },
    })
}

pub fn module05_scenario(world: &AcpcWorld) -> Scenario {
    let detail_output = (1..=8)
        .map(|index| {
            if index == 1 {
                "DETAIL_OUTPUT_LINE_01 detail-output-visible-only-in-full-mode out-end-01"
                    .to_owned()
            } else {
                format!("DETAIL_OUTPUT_LINE_{index:02} out-end-{index:02}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    let mut scenario = pty_mock_scenario(world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.attach = Some(AttachScript {
        expect_session_id: Some("pty-session".into()),
        steps: vec![state("idle"), finish()],
        ..AttachScript::default()
    });
    scenario.prompts = vec![
        PromptScript {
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
                        "rawOutput": {"output": detail_output},
                    }),
                },
                text("detail done"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("markdown link".into()),
            ack: None,
            steps: vec![
                text(
                    "# See [tmp/plan/02-head.md](file:///home/user/tmp/plan/02-head.md) details\n\n- [tmp/plan/01-file.md](file:///home/user/tmp/plan/01-file.md) — preserving @ on accept",
                ),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("question bare".into()),
            ack: None,
            steps: vec![
                Step::Elicit(ElicitStep {
                    id: "pty-question-bare".into(),
                    mode: "form".into(),
                    message: "Bare ordering probe".into(),
                    requested_schema: Some(question_bare_schema()),
                    expect_action: Some("accept".into()),
                    expect_content: Some(json!({
                        "q_b": "b1",
                        "q_a": "a1",
                        "q_d": "d1",
                        "q_c": "c1",
                    })),
                    ..ElicitStep::default()
                }),
                text("bare:b1:a1:d1:c1"),
                finish(),
            ],
        },
    ];
    scenario
}

#[tokio::test]
async fn module05_acceptance() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = module05_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "detail test").await?;
    wait_screen(&pty, "detail done", 8).await?;
    settle(400).await;
    assert_screen(&pty, "detail-output-visible-only-in-full-mode");
    assert_screen(&pty, "out-end-01");
    assert_screen(&pty, "$ echo detail-output");
    let hidden_detail = (1..=8)
        .map(|index| format!("DETAIL_OUTPUT_LINE_{index:02}"))
        .find(|needle| !pty.screen_text().contains(needle))
        .expect("concise tool output was not bounded");
    assert_screen_absent(&pty, "thinking deeply about the detail test");
    pty.write(b"\x0f")?;
    wait_screen(&pty, "thinking deeply about the detail test", 5).await?;
    assert_screen(&pty, &hidden_detail);
    pty.write(b"\x0f")?;
    settle(500).await;
    assert_screen_absent(&pty, "thinking deeply about the detail test");
    assert_screen_absent(&pty, &hidden_detail);
    assert_screen(&pty, "detail-output-visible-only-in-full-mode");

    type_line(&pty, "markdown link").await?;
    wait_screen(&pty, "preserving @ on accept", 8).await?;
    assert_screen_absent(&pty, "file:///");
    assert_screen(&pty, "tmp/plan/01-file.md");
    assert_screen(&pty, "tmp/plan/02-head.md");

    type_line(&pty, "question bare").await?;
    wait_screen(&pty, "Bee question?", 8).await?;
    assert_screen_absent(&pty, "Ay question?");
    assert_screen(&pty, "○");
    assert_screen_absent(&pty, "( )");
    settle(200).await;
    pty.write_str("n")?;
    wait_screen(&pty, "Note", 3).await?;
    pty.write_str("bee note\r")?;
    settle(200).await;
    pty.write_str("1")?;
    wait_screen(&pty, "Ay question?", 4).await?;
    pty.write_str("1")?;
    wait_screen(&pty, "Dee question?", 4).await?;
    pty.write_str("1")?;
    wait_screen(&pty, "Cee question?", 4).await?;
    pty.write_str("1")?;
    wait_screen(&pty, "Review answers", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "bare:b1", 8).await?;
    settle(500).await;
    assert_screen(&pty, "bee note");
    assert_screen(&pty, "Bee question?");

    type_line(&pty, "/resume").await?;
    wait_screen(&pty, "main · open", 5).await?;
    pty.write(ESC)?;
    type_line(&pty, "/new").await?;
    wait_screen_clear(&pty, &["bee note"], 5).await?;
    type_line(&pty, "/resume").await?;
    wait_screen(&pty, "main · just now", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Opened session #", 8).await?;
    settle(500).await;
    assert_screen(&pty, "Bee question?");
    assert_screen(&pty, "bee note");
    exit_success(pty, "module05 acceptance TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
