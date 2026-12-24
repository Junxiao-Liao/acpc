use super::support::*;

#[tokio::test]
async fn history_commit_failure() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER aborting_agent_update BEFORE INSERT ON session_events \
             WHEN NEW.kind = 'agent_update' BEGIN SELECT RAISE(ABORT, 'forced history failure'); END",
            (),
        )
        .await?;
    drop(connection);

    let pty = spawn_tui(&world, &[])?;
    settle(800).await;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("trigger write failure\r")?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let output = plain_output(&pty);
        if output.contains("forced history failure") || output.contains("Session driver stopped") {
            break;
        }
        if Instant::now() >= deadline {
            let tail = plain_output(&pty);
            anyhow::bail!(
                "commit failure was not surfaced; screen:\n{}\noutput tail:\n{}",
                pty.screen_text(),
                tail_slice(&tail, 2000)
            );
        }
        settle(100).await;
    }
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "commit failure TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("forced history failure") || out.contains("Session driver stopped"),
        "commit failure was not surfaced"
    );
    Ok(())
}
