use super::support::*;

const EXPORT_FAILED: &str = "Not exported";

#[tokio::test]
async fn an_error_stays_in_its_place_when_older_pages_are_read() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let workspace = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &workspace, 120, false, false).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer-119", 10).await?;
    pty.write_str("/export missing/folder/chat.md\r")?;
    wait_screen(&pty, EXPORT_FAILED, 5).await?;
    turn_pages_until_shown(&pty, PAGE_UP, "answer-3 ").await?;
    wait_screen_clear(&pty, &[EXPORT_FAILED], 10).await?;
    pty.write(END)?;
    wait_screen(&pty, "answer-119", 5).await?;
    let screen = pty.screen_text();
    assert_eq!(screen.matches(EXPORT_FAILED).count(), 1, "{screen}");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
