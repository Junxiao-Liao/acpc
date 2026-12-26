use super::support::*;

#[tokio::test]
async fn lazy_launch_and_failed_draft() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    let pty = spawn_tui(&world, &[])?;
    settle(800).await;
    assert!(
        !world.pid_file.exists(),
        "harness process started before the first prompt"
    );
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("lazy launch draft\r")?;
    wait_output(&pty, "echo(model-alpha): lazy launch draft", 6).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "lazy launch TUI exited with {:?}",
        outcome.status
    );
    assert!(
        world.pid_file.exists(),
        "first prompt did not launch the harness process"
    );
    let compact: String = plain_text(&outcome.output).split_whitespace().collect();
    assert!(
        compact.contains("echo(model-alpha):lazylaunchdraft"),
        "deferred prompt was not sent"
    );

    let fail_world = AcpcWorld::new();
    acpc_e2e::seed_harness(
        &fail_world.data_dir,
        "missing",
        &fail_world.path("definitely-missing-agent"),
        &[],
        &[],
        true,
    )?;
    let failed = spawn_tui(&fail_world, &[])?;
    settle(800).await;
    wait_screen(&failed, "Type a message", 10).await?;
    failed.write_str("keep this draft\r")?;
    wait_output(&failed, "The session could not start", 6).await?;
    let screen = failed.screen_text();
    assert!(
        screen.contains("keep this draft"),
        "failed launch did not preserve draft on screen:\n{screen}"
    );
    exit_tui(&failed).await?;
    let outcome = failed.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "failed launch TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("The session could not start"),
        "missing launch failure notice"
    );
    let compact: String = out.split_whitespace().collect();
    assert!(
        compact.contains("keepthisdraft"),
        "failed launch did not preserve draft"
    );
    Ok(())
}

#[tokio::test]
async fn failed_launch_returns_every_unsent_prompt_to_the_composer() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    acpc_e2e::seed_harness(
        &world.data_dir,
        "failing",
        Path::new("/bin/sh"),
        &["-c".to_owned(), "sleep 3; exit 1".to_owned()],
        &[],
        true,
    )?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("first request\r")?;
    wait_screen(&pty, "Connecting", 5).await?;
    assert_screen(&pty, "◌ first request");
    pty.write_str("second request\r")?;
    wait_screen(&pty, "2 queued", 5).await?;
    pty.write_str("unfinished draft")?;
    wait_screen(&pty, "The session could not start", 10).await?;
    for text in ["first request", "second request", "unfinished draft"] {
        assert_screen(&pty, text);
    }

    pty.write(CTRL_C)?;
    wait_screen_clear(&pty, &["unfinished draft"], 5).await?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (2)", 5).await?;
    focus_row_down(&pty, "main", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "● main", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;
    pty.write_str("third request\r")?;
    wait_output(&pty, "echo(model-alpha): third request", 6).await?;
    settle(800).await;
    assert_screen_absent(&pty, "second request");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
