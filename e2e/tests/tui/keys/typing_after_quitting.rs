use super::support::*;

const BETWEEN_TWO_TYPED_LETTERS: Duration = Duration::from_millis(10);
const THEN_READ_A_LINE: &str = "\"$0\" \"$@\"; read -r line; echo \"the shell read: $line\"";

#[tokio::test]
async fn keys_typed_after_quitting_reach_the_next_program() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        steps: vec![
            text("busy with something"),
            Step::WaitFile {
                path: world.path("never").display().to_string(),
                timeout_ms: Some(60_000),
            },
        ],
        ..PromptScript::default()
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = PtySession::spawn_sized(
        "sh",
        &[
            "-c".into(),
            THEN_READ_A_LINE.into(),
            acpc_e2e::resolve_acpc_bin().display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
        COLS,
        ROWS,
    )?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    pty.write_str("begin\r")?;
    wait_screen(&pty, "busy with something", 10).await?;
    pty.write(CTRL_C)?;
    wait_screen(&pty, "cancelling", 5).await?;
    pty.write(CTRL_C)?;
    wait_screen(&pty, "Ctrl+C again to exit", 5).await?;
    exit_tui(&pty).await?;
    for letter in "echo next".chars() {
        pty.write_str(&letter.to_string())?;
        tokio::time::sleep(BETWEEN_TWO_TYPED_LETTERS).await;
    }
    pty.write(ENTER)?;
    wait_screen(&pty, "the shell read: echo next", 10).await?;
    assert!(pty.wait_exit(5).await?.status.success());
    Ok(())
}
