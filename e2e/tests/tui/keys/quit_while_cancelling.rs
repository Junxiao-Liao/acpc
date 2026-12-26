use super::support::*;

#[tokio::test]
async fn ctrl_c_quits_while_an_agent_ignores_the_cancel() -> anyhow::Result<()> {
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
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    pty.write_str("begin\r")?;
    wait_screen(&pty, "busy with something", 10).await?;
    pty.write(CTRL_C)?;
    wait_screen(&pty, "cancelling", 5).await?;
    pty.write(CTRL_C)?;
    wait_screen(&pty, "Press Ctrl+C again to exit.", 5).await?;
    pty.write(CTRL_C)?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
