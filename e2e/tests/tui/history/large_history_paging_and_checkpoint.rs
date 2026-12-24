use super::support::*;

async fn corrupt_checkpoint(data_dir: &Path) -> anyhow::Result<String> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT head, state_json, facts_json, checksum FROM session_history_checkpoints LIMIT 1",
            (),
        )
        .await?;
    let original_checksum = {
        let row = rows
            .next()
            .await?
            .ok_or_else(|| anyhow::anyhow!("opening latest history did not create a checkpoint"))?;
        row.get::<String>(3)?
    };
    drop(rows);
    connection
        .execute(
            "UPDATE session_history_checkpoints SET checksum = 'corrupted'",
            (),
        )
        .await?;
    Ok(original_checksum)
}

async fn assert_checkpoint_rebuilt(data_dir: &Path, original_checksum: &str) -> anyhow::Result<()> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT checksum FROM session_history_checkpoints LIMIT 1",
            (),
        )
        .await?;
    let repaired = rows
        .next()
        .await?
        .ok_or_else(|| anyhow::anyhow!("checkpoint row missing after rebuild"))?
        .get::<String>(0)?;
    assert_ne!(repaired, "corrupted", "mutated checkpoint was not rebuilt");
    assert_eq!(
        repaired, original_checksum,
        "rebuilt checkpoint changed unexpectedly"
    );
    Ok(())
}

#[tokio::test]
async fn large_history_paging_and_checkpoint() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &cwd, 13, true, false).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12", 20).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "large history open exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "latest marker missing from 10000-row history"
    );
    assert!(
        !out.contains("answer-0"),
        "oldest turn unexpectedly included in latest page"
    );

    let original_checksum = corrupt_checkpoint(&world.data_dir).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12", 20).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mutated checkpoint open exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "mutated checkpoint prevented correct rebuild"
    );
    assert_checkpoint_rebuilt(&world.data_dir, &original_checksum).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer-12", 15).await?;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("answer-0"),
        "older turn visible before paging"
    );
    page_until_visible(&pty, "answer-0", 15, 80).await?;
    let final_screen = pty.screen_text();
    assert!(
        final_screen.contains("answer-0"),
        "older page did not load:\n{final_screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "older history paging exited with {:?}",
        outcome.status
    );
    assert!(
        final_screen.contains("answer-0"),
        "older page did not load: {final_screen}"
    );
    Ok(())
}
