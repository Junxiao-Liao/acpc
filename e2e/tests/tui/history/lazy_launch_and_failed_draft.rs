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
    wait_output(&failed, "Launch failed", 6).await?;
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
        out.contains("Launch failed"),
        "missing launch failure notice"
    );
    let compact: String = out.split_whitespace().collect();
    assert!(
        compact.contains("keepthisdraft"),
        "failed launch did not preserve draft"
    );
    Ok(())
}
