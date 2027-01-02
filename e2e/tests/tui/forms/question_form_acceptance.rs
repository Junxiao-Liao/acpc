use super::support::*;

const OPEN_FORM: &str = "Ctrl+F hide";

pub fn flat_screen(pty: &PtySessionHandle) -> String {
    pty.screen_text()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn single_question_schema() -> Value {
    json!({
        "type": "object",
        "required": ["question_1"],
        "properties": {
            "question_1": {
                "type": "string",
                "title": "Pick the only option?",
                "oneOf": [
                    {"const": "alpha", "title": "Alpha"},
                    {"const": "beta", "title": "Beta"},
                ],
            },
            "question_1_note": {
                "type": "string",
                "title": "Note for only option",
            },
        },
    })
}

async fn complete_single_question(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write_str("question one\r")?;
    wait_screen(pty, "Pick the only option?", 6).await?;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("○") && screen.contains("1   Alpha"),
        "single-choice marks invalid:\n{screen}"
    );
    assert!(
        !screen.contains("[ ] Q1") && !screen.contains("✓ Submit"),
        "single-question form still shows redundant tabs:\n{screen}"
    );
    wait_until_early_answers_count().await;
    pty.write(ENTER)?;
    wait_screen(pty, "one:alpha", 6).await?;
    wait_screen(pty, COMPOSER, 6).await
}

async fn answer_storage_question_with_custom_choice(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write_str("question test\r")?;
    wait_screen(pty, "Which storage engine?", 6).await?;
    wait_screen(pty, "Enter choose", 6).await?;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("○") && screen.contains("1   SQLite"),
        "choice marks invalid:\n{screen}"
    );
    assert!(
        screen.contains("1/2"),
        "multi-question progress missing:\n{screen}"
    );
    wait_until_early_answers_count().await;
    pty.write_str("n")?;
    pty.write_str("storage note")?;
    wait_screen(pty, "Note: storage note", 5).await?;
    pty.write_str("\r")?;
    wait_screen(pty, "Enter choose", 5).await?;
    pty.write_str("3")?;
    wait_screen(pty, "type your own answer", 5).await?;
    wait_screen(pty, "Esc back to options", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("Which storage engine?"),
        "question title scrolled away while editing Other:\n{screen}"
    );
    assert!(
        screen.contains("Esc back to options"),
        "Other footer missing:\n{screen}"
    );
    pty.write_str("custom storage")?;
    wait_screen(pty, "Other: custom storage", 5).await?;
    pty.write(b"\x1b")?;
    wait_screen_clear(pty, &["Esc back to options"], 5).await?;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("Cancel without answering?"),
        "Esc inside Other opened cancel confirmation instead of leaving edit mode:\n{screen}"
    );
    pty.write_str("\r")?;
    wait_screen(pty, "Esc back to options", 5).await?;
    pty.write_str("\r")?;
    wait_screen(pty, "Target platforms?", 5).await?;
    Ok(())
}

async fn answer_platform_question_with_note(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let screen = pty.screen_text();
    assert!(
        screen.contains("[ ]") && !screen.contains("☐"),
        "multi-choice checkbox glyphs invalid:\n{screen}"
    );
    assert!(
        screen.contains("2/2"),
        "multi-question progress missing on question 2:\n{screen}"
    );
    assert!(
        screen.contains("Enter toggle"),
        "multi-choice footer missing:\n{screen}"
    );
    pty.write_str("1")?;
    wait_screen(pty, "1 [✓]", 5).await?;
    pty.write_str("2")?;
    wait_screen(pty, "2 [✓]", 5).await?;
    pty.write_str("n")?;
    pty.write_str("platform note")?;
    wait_screen(pty, "Note: platform note", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("Target platforms?"),
        "question title scrolled away while editing a note:\n{screen}"
    );
    pty.write_str("\r")?;
    wait_screen(pty, "Enter toggle", 5).await?;
    pty.write(TAB)?;
    Ok(())
}

fn assert_custom_answers_summarized(pty: &PtySessionHandle) {
    let flat = flat_screen(pty);
    assert!(
        flat.contains("Which storage engine? custom storage"),
        "custom Other summary did not use the parent question title:\n{}",
        pty.screen_text()
    );
    assert!(
        flat.contains("Target platforms? Linux, macOS"),
        "the summary does not show the chosen labels:\n{}",
        pty.screen_text()
    );
    assert!(
        flat.contains("note: storage note"),
        "question note missing from summary:\n{}",
        pty.screen_text()
    );
    assert!(
        !flat.contains("Other: custom storage"),
        "custom Other summary used the companion field title:\n{}",
        pty.screen_text()
    );
}

async fn complete_multi_question(pty: &PtySessionHandle) -> anyhow::Result<()> {
    answer_storage_question_with_custom_choice(pty).await?;
    answer_platform_question_with_note(pty).await?;
    wait_screen(pty, "Review answers", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("custom storage"),
        "custom Other missing from review:\n{screen}"
    );
    pty.write(ENTER)?;
    wait_screen(
        pty,
        "q:custom storage:storage note:linux,macos:platform note",
        6,
    )
    .await?;
    wait_screen(pty, COMPOSER, 6).await?;
    assert_custom_answers_summarized(pty);
    Ok(())
}

async fn exercise_cancel_confirmation(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write_str("question test\r")?;
    wait_screen(pty, OPEN_FORM, 6).await?;
    pty.write(b"\x1b")?;
    wait_screen(pty, "Cancel without answering?", 5).await?;
    pty.write(b"\x1b")?;
    wait_screen_clear(pty, &["Cancel without answering?"], 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains(OPEN_FORM),
        "form closed instead of resuming edit:\n{screen}"
    );
    pty.write(b"\x1b")?;
    wait_screen(pty, "Cancel without answering?", 5).await?;
    pty.write_str("n")?;
    wait_screen_clear(pty, &["Cancel without answering?"], 5).await?;
    let screen = pty.screen_text();
    assert!(screen.contains(OPEN_FORM), "N closed the form:\n{screen}");
    pty.write(b"\x1b")?;
    wait_screen(pty, "Cancel without answering?", 5).await?;
    pty.write_str("\r")?;
    wait_screen(pty, "Cancelled · ", 4).await?;
    wait_screen(pty, COMPOSER, 4).await?;
    let screen = type_into_composer(pty, "typed after the form").await?;
    assert!(
        !screen.contains(OPEN_FORM),
        "cancelled form re-opened while resolution was in flight:\n{screen}"
    );
    clear_composer(pty, "typed after the form").await
}

#[tokio::test]
async fn question_form_acceptance() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = base_scenario(&world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("question one".into()),
            ack: None,
            steps: vec![
                elicit_step(
                    "pty-question-one",
                    "Single decision",
                    single_question_schema(),
                    "accept",
                    Some(json!({"question_1": "alpha"})),
                ),
                text("one:alpha"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("question test".into()),
            ack: None,
            steps: vec![
                elicit_step(
                    "pty-question",
                    "Architecture decisions",
                    multi_question_schema(),
                    "accept",
                    Some(json!({
                        "question_1_other": "custom storage",
                        "question_1_note": "storage note",
                        "question_2": ["linux", "macos"],
                        "question_2_note": "platform note",
                    })),
                ),
                text("q:custom storage:storage note:linux,macos:platform note"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("question test".into()),
            ack: None,
            steps: vec![
                elicit_step(
                    "pty-question-again",
                    "Architecture decisions",
                    multi_question_schema(),
                    "cancel",
                    None,
                ),
                finish(),
            ],
        },
    ];
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;

    complete_single_question(&pty).await?;
    complete_multi_question(&pty).await?;
    exercise_cancel_confirmation(&pty).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "question form acceptance TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("q:custom storage:storage note:linux,macos:platform note"),
        "custom question submission missing from output"
    );
    world.assert_clean_fixture();
    Ok(())
}
