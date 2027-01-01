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
    pty.write_str("@READ")?;
    wait_screen(pty, "README.md", 4).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains(" Files "),
        "file completion popup missing:\n{screen}"
    );
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(TAB)?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("@README.md"),
        "accept did not insert the completed path:\n{screen}"
    );
    for _ in 0..11 {
        pty.write(b"\x7f")?;
        settle(20).await;
    }
    settle(200).await;

    pty.write_str("/th")?;
    wait_screen(pty, "Change the colors", 5).await?;
    pty.write(TAB)?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("/theme"),
        "Tab did not complete the slash command:\n{screen}"
    );
    for _ in 0..8 {
        pty.write(b"\x7f")?;
        settle(30).await;
    }

    Ok(())
}

async fn answer_questions_with_note(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write_str("question test\r")?;
    wait_screen(pty, "Which storage engine?", 6).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("SQLite") && screen.contains("Embedded file database"),
        "question options or descriptions missing:\n{screen}"
    );
    settle(300).await;
    pty.write_str("n")?;
    settle(80).await;
    pty.write_str("fast path\r")?;
    settle(100).await;
    pty.write_str("2")?;
    wait_screen(pty, "Target platforms?", 5).await?;
    pty.write_str("1")?;
    settle(80).await;
    pty.write_str("2")?;
    settle(80).await;
    pty.write(TAB)?;
    wait_screen(pty, "Review answers", 5).await?;
    pty.write_str("\r")?;
    wait_screen(pty, "q:postgres:fast path:linux,macos", 6).await?;
    Ok(())
}

#[tokio::test]
async fn interactive_ux_upgrades() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_ux_scenario(&world)?;

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("alpha beta")?;
    settle(80).await;
    pty.write(b"\x1b[1;5D")?;
    settle(80).await;
    pty.write_str("mid \r")?;
    wait_screen(&pty, "echo(model-alpha): alpha mid beta", 6).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("main/model-alpha"),
        "harness/model attribution missing:\n{screen}"
    );

    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "Allow Edits", 5).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "Bypass", 5).await?;
    assert!(
        !pty.screen_text()
            .lines()
            .last()
            .unwrap_or_default()
            .contains("Auto"),
        "unsupported native auto mode was offered:\n{}",
        pty.screen_text()
    );
    pty.write_str("approval keep\r")?;
    wait_screen(&pty, "approval done", 6).await?;

    complete_file_path_and_slash_command(&pty).await?;
    let pasted = (0..30)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    pty.write_str(&format!("\x1b[200~{pasted}\x1b[201~"))?;
    settle(500).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("[Pasted 30 lines]"),
        "large paste did not collapse into a chip:\n{screen}"
    );
    pty.write_str(" chip probe\r")?;
    wait_screen(&pty, "line 5", 5).await?;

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
