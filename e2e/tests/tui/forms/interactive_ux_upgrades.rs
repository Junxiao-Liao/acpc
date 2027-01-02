use super::approval_modes::{bottom_row, step_to_mode};
use super::support::*;

fn seed_ux_scenario(world: &AcpcWorld) -> anyhow::Result<()> {
    std::fs::create_dir_all(world.workspace.join("src"))?;
    std::fs::write(
        world.workspace.join("src").join("main.rs"),
        "fn main() {}\n",
    )?;
    std::fs::write(world.workspace.join("README.md"), "seed\n")?;
    let mut scenario = base_scenario(world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("alpha mid beta".into()),
            ack: None,
            steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
        },
        PromptScript {
            expect_text: Some("approval keep".into()),
            ack: None,
            steps: vec![
                Step::Permission(PermissionStep {
                    id: "pty-permission".into(),
                    title: "live approval survives paging".into(),
                    expect_outcome: Some("selected".into()),
                    ..PermissionStep::default()
                }),
                text("approval done"),
                finish(),
            ],
        },
        echo_script(),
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
                        "question_1": "postgres",
                        "question_1_note": "fast path",
                        "question_2": ["linux", "macos"],
                    })),
                ),
                text("q:postgres:fast path:linux,macos"),
                finish(),
            ],
        },
    ];
    world.seed_fake_harness("main", &scenario);
    Ok(())
}

async fn complete_file_path_and_slash_command(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_into_composer(pty, "@READ").await?;
    wait_until_screen(pty, "the list of files with README.md", |screen| {
        screen.contains(" Files ") && screen.contains("README.md")
    })
    .await?;
    pty.write(DOWN)?;
    pty.write(TAB)?;
    wait_for_composer_text(pty, "@README.md").await?;
    clear_composer(pty, "@README.md ").await?;

    pty.write_str("/th")?;
    wait_screen(pty, "Change the colors", 5).await?;
    pty.write(TAB)?;
    wait_for_composer_text(pty, "/theme").await?;
    clear_composer(pty, "/theme ").await?;
    wait_screen(pty, COMPOSER, 5).await
}

async fn answer_questions_with_note(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write_str("question test\r")?;
    wait_screen(pty, "Which storage engine?", 6).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("SQLite") && screen.contains("Embedded file database"),
        "question options or descriptions missing:\n{screen}"
    );
    wait_until_early_answers_count().await;
    press_and_wait_until_gone(pty, b"n", "Enter choose").await?;
    press_and_wait_for_text(pty, b"fast path", "Note: fast path").await?;
    press_and_wait_for_text(pty, ENTER, "Enter choose").await?;
    press_and_wait_for_text(pty, b"2", "Target platforms?").await?;
    press_and_wait_for_text(pty, b"1", "1 [✓]").await?;
    press_and_wait_for_text(pty, b"2", "2 [✓]").await?;
    press_and_wait_for_text(pty, TAB, "Review answers").await?;
    pty.write(ENTER)?;
    wait_screen(pty, "q:postgres:fast path:linux,macos", 6).await?;
    Ok(())
}

#[tokio::test]
async fn interactive_ux_upgrades() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_ux_scenario(&world)?;

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_into_composer(&pty, "alpha beta").await?;
    pty.write(b"\x1b[1;5D")?;
    pty.write_str("mid ")?;
    wait_for_composer_text(&pty, "alpha mid beta").await?;
    let screen = send_and_wait_for_the_end(&pty, "", "echo(model-alpha): alpha mid beta").await?;
    assert!(
        screen.contains("main/model-alpha"),
        "harness/model attribution missing:\n{screen}"
    );

    step_to_mode(&pty, "Allow Edits").await?;
    let screen = step_to_mode(&pty, "Bypass").await?;
    assert!(
        !bottom_row(&screen).contains("Auto"),
        "unsupported native auto mode was offered:\n{screen}"
    );
    send_and_wait_for_the_end(&pty, "approval keep", "approval done").await?;

    complete_file_path_and_slash_command(&pty).await?;
    let pasted = (0..30)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    pty.write_str(&format!("\x1b[200~{pasted}\x1b[201~"))?;
    wait_screen(&pty, "[Pasted 30 lines]", 5).await?;
    send_and_wait_for_the_end(&pty, " chip probe", "line 5").await?;

    answer_questions_with_note(&pty).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "interactive UX upgrades TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("q:postgres:fast path:linux,macos"),
        "question submission missing from output"
    );
    world.assert_clean_fixture();
    Ok(())
}
