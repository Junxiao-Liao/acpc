use super::support::*;

#[tokio::test]
async fn offline_history_hides_stale_approval() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &cwd, 13, false, true).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12", 6).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "stale approval history exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "history missing in stale approval check"
    );
    assert!(
        !out.contains("stale approval must not be actionable"),
        "offline history surfaced a stale approval"
    );
    Ok(())
}
