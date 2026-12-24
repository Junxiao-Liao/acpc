use super::support::*;

#[tokio::test]
async fn failure_status() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("fail worker", "lead-final: results synthesis"),
    );
    let worker = worker_scenario(
        &world,
        vec![
            worker_thought(),
            worker_tool("running"),
            worker_usage(),
            worker_tool("completed"),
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
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "a5 failure").await?;
    wait_screen(&pty, "failed", 9).await?;
    wait_screen(&pty, COMPOSER, 9).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Worker · hel") && line.contains('×')),
        "failed worker did not use the failure glyph:\n{screen}"
    );
    assert!(
        !lines.iter().any(|line| line.contains("✓ Worker · hel")),
        "failed worker rendered as done:\n{screen}"
    );
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "orchestration answer was empty", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "failed");
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    exit_success(pty, "A5 failure TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
