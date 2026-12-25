use super::support::*;

fn worker_row(screen: &str) -> Option<String> {
    screen
        .lines()
        .map(|line| char_prefix(line, 74))
        .find(|line| line.contains("Worker · helper") && line.contains("running"))
}

#[tokio::test]
async fn a_quiet_running_worker_keeps_its_time_moving() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release = world.path("release-worker");
    let lead = lead_scenario(
        &world,
        lead_scripts_single("wait quietly", "lead-final: results synthesis"),
    );
    let worker = worker_scenario(
        &world,
        vec![
            Step::WaitFile {
                path: release.display().to_string(),
                timeout_ms: Some(20_000),
            },
            worker_usage(),
            text("quiet-worker-done"),
            finish(),
        ],
    );
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "start the quiet worker").await?;
    wait_for(&pty, "a running worker row", 10, |screen| {
        worker_row(screen).is_some()
    })
    .await?;
    settle(500).await;
    let first = worker_row(&pty.screen_text());
    settle(2_500).await;
    let second = worker_row(&pty.screen_text());
    assert!(second.is_some(), "worker row left the screen");
    assert_ne!(
        first, second,
        "the running time in the transcript stood still"
    );
    std::fs::write(&release, "")?;
    wait_screen(&pty, "lead-final: results synthesis", 10).await?;
    exit_success(pty, "quiet worker TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
