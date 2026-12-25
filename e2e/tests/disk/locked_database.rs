use super::support::*;

const LONGER_THAN_ONE_WRITE_WAITS: Duration = Duration::from_secs(12);

fn wait_for(path: &Path) -> Step {
    Step::WaitFile {
        path: path.display().to_string(),
        timeout_ms: Some(60_000),
    }
}

#[tokio::test]
async fn an_answer_is_complete_after_the_database_was_locked_for_long() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let locked = world.path("database-is-locked");
    let unlocked = world.path("database-is-unlocked");
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("written before"),
            wait_for(&locked),
            text("written during"),
            wait_for(&unlocked),
            text("written after"),
            finish(),
        ],
    }];
    world.seed_fake_harness("answering", &scenario);
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--harness", "answering", "--prompt", "hello"]);
    let app = CliSession::spawn_command(command)?;
    app.wait_stdout("written before", 1, 20).await?;
    let other = db::connect(&world.data_dir).await?;
    other.execute("BEGIN IMMEDIATE", ()).await?;
    std::fs::write(&locked, "")?;
    app.wait_stdout("written during", 1, 20).await?;
    sleep(LONGER_THAN_ONE_WRITE_WAITS).await;
    other.execute("COMMIT", ()).await?;
    drop(other);
    std::fs::write(&unlocked, "")?;
    let outcome = app.wait_exit(30).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    for part in ["written before", "written during", "written after"] {
        let stored = db::scalar_count(
            &world.data_dir,
            &format!("SELECT COUNT(*) FROM session_events WHERE payload LIKE '%{part}%'"),
        )
        .await?;
        assert_eq!(stored, 1, "{part}");
    }
    Ok(())
}
