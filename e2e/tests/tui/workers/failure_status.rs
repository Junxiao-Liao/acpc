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
    let screen = wait_for_the_end_with(&pty, "lead-final: results synthesis").await?;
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
    open_workers_list(&pty).await?;
    press_and_wait_for_text(&pty, ENTER, "acpc › Worker · helper").await?;
    wait_screen(&pty, "the agent's answer was empty", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "failed");
    let details = pty.screen_text();
    let reasons = details.matches("the agent's answer was empty").count();
    assert_eq!(reasons, 1, "{details}");
    press_and_wait_for_text(&pty, ESC, WORKERS_LIST).await?;
    leave_workers_list(&pty).await?;
    let screen = pty.screen_text();
    let still_marked = |line: &str| line.contains('▸') && line.contains("× helper");
    assert!(!screen.lines().any(still_marked), "{screen}");
    exit_success(pty, "A5 failure TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn a_cancelled_worker_says_so_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let until_cancelled = || {
        vec![
            Step::WaitCancel,
            Step::Finish {
                stop_reason: Some("cancelled".into()),
            },
        ]
    };
    let mut leading = vec![delegate("helper", "tidy the build")];
    leading.extend(until_cancelled());
    let lead = lead_scenario(&world, vec![script(leading)]);
    let mut working = vec![text("half of the work")];
    working.extend(until_cancelled());
    let worker = worker_scenario(&world, working);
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
    type_prompt(&pty, "tidy up").await?;
    wait_screen(&pty, "half of the work", 9).await?;
    pty.write(ESC)?;
    let screen = wait_until_screen(&pty, "the cancelled worker and turn", |screen| {
        ["Worker · helper · cancelled", "Turn cancelled", COMPOSER]
            .iter()
            .all(|shown| screen.contains(shown))
    })
    .await?;
    for absent in ["worker 'helper' cancelled", "Done before it stopped"] {
        assert!(!screen.contains(absent), "{absent:?} is shown:\n{screen}");
    }
    assert!(!screen.contains("half of the work"), "{screen}");
    exit_success(pty, "cancelled worker TUI").await?;
    Ok(())
}
