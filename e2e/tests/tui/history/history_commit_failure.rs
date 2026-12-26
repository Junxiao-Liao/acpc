use super::support::*;

#[tokio::test]
async fn history_commit_failure() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("begin-the-answer");
    let mut scenario = echo_scenario(&world);
    scenario.capabilities.mid_turn_prompts = false;
    scenario.capabilities.mid_turn_steer = false;
    scenario.prompts[0].steps.insert(
        0,
        Step::WaitFile {
            path: gate.display().to_string(),
            timeout_ms: Some(20_000),
        },
    );
    world.seed_fake_harness("main", &scenario);
    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER aborting_agent_update BEFORE INSERT ON session_events \
             WHEN NEW.payload LIKE '%echo(model-alpha)%' BEGIN SELECT RAISE(ABORT, 'forced history failure'); END",
            (),
        )
        .await?;
    drop(connection);

    let pty = spawn_tui(&world, &[])?;
    settle(800).await;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("trigger write failure\r")?;
    wait_screen(&pty, "working", 10).await?;
    for (count, message) in ["first waiting", "/deep-research second waiting"]
        .into_iter()
        .enumerate()
    {
        pty.write_str(&format!("{message}\r"))?;
        wait_screen(&pty, &format!("{} queued", count + 1), 5).await?;
    }
    pty.write_str("my draft")?;
    std::fs::write(&gate, "")?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let output = plain_output(&pty);
        if output.contains("forced history failure") || output.contains("The session stopped") {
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
    wait_screen_clear(&pty, &["2 queued"], 10).await?;
    let screen = pty.screen_text();
    let places = ["first waiting", "/deep-research second waiting", "my draft"]
        .map(|text| screen.rfind(text));
    assert!(places.is_sorted() && !places.contains(&None), "{screen}");
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "commit failure TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("forced history failure") || out.contains("The session stopped"),
        "commit failure was not surfaced"
    );
    Ok(())
}
