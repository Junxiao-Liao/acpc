use super::support::*;

#[tokio::test]
async fn plain_mode_names_each_worker_on_a_line_of_its_own() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scripts = lead_scripts_single("tidy the build", "lead-final: tidied");
    if let Some(first) = scripts.first_mut() {
        first.steps.insert(0, text("I hand this over."));
    }
    let lead = lead_scenario(&world, scripts);
    let mut steps = vec![Step::Permission(acpc_e2e::fake_acp_spec::PermissionStep {
        id: "worker-permission".into(),
        title: "worker mutating tool".into(),
        command: Some("rm -rf build".into()),
        expect_outcome: Some("selected".into()),
        ..acpc_e2e::fake_acp_spec::PermissionStep::default()
    })];
    steps.extend(worker_success_steps(0));
    let worker = worker_scenario(&world, steps);
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    acpc_e2e::db_fixtures::set_approval_mode(&world.data_dir, "manual").await?;
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--plain",
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    wait_screen(&pty, "Session: ", 20).await?;
    pty.write_str("tidy up\r")?;
    for expected in [
        "Worker · helper · Approval: worker mutating tool",
        "$ rm -rf build",
        "/approve, /deny, /always-this-session (rm …), /cancel",
    ] {
        wait_screen(&pty, expected, 10).await?;
    }
    pty.write_str("/approve\r")?;
    wait_screen(&pty, "lead-final: tidied", 10).await?;

    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().map(str::trim_end).collect();
    for expected in ["I hand this over.", "helper: running", "helper: done"] {
        assert!(
            lines.contains(&expected),
            "{expected:?} has no line of its own:\n{screen}"
        );
    }
    assert!(
        lines
            .iter()
            .any(|line| line.starts_with("helper report: worker-done")),
        "the report does not name its worker:\n{screen}"
    );
    pty.write(acpc_e2e::tui_support::END_OF_INPUT)?;
    pty.wait_exit(8).await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn one_shot_runs_print_what_a_worker_writes_on_lines_with_its_name() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("tidy the build", "lead-final: tidied"),
    );
    let worker = worker_scenario(
        &world,
        vec![
            Step::Chunks {
                pieces: vec!["I am ".into(), "tidying".into()],
                message_id: None,
            },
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
    let workers = ["--worker", "worker", "--allow-automated-workers"];
    let completed = world.prompt_extra("lead", "tidy up", &workers).await;
    ensure!(completed.success(), "{}", completed.stderr);
    ensure!(completed.stdout.trim() == "lead-final: tidied");
    let lines: Vec<&str> = completed.stderr.lines().collect();
    for expected in [
        "helper: running",
        "helper › I am tidying",
        "helper report: I am tidying",
        "helper: done",
    ] {
        ensure!(
            lines.contains(&expected),
            "{expected:?} has no line of its own:\n{}",
            completed.stderr
        );
    }
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn one_shot_runs_keep_the_lines_of_two_busy_workers_whole() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let begin = vec![delegate("api", "task"), delegate("ui", "task"), finish()];
    let finished = script(vec![text("lead-final"), finish()]);
    let lead = lead_scenario(&world, vec![script(begin), finished]);
    let steps: Vec<Step> = ["One ", "two ", "three\n\n", "four ", "five"]
        .iter()
        .flat_map(|word| {
            let piece = Step::Chunks {
                pieces: vec![(*word).into()],
                message_id: Some("worker-text".into()),
            };
            [piece, Step::Delay { ms: 100 }]
        })
        .chain([finish()])
        .collect();
    let worker = worker_scenario(&world, steps);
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
    let workers = ["--worker", "worker", "--allow-automated-workers"];
    let completed = world.prompt_extra("lead", "tidy up", &workers).await;
    ensure!(completed.success(), "{}", completed.stderr);
    let mut written: Vec<&str> = completed
        .stderr
        .lines()
        .filter(|line| line.contains(" › "))
        .collect();
    written.sort_unstable();
    let whole_lines = [
        "api › One two three",
        "api › four five",
        "ui › One two three",
        "ui › four five",
    ];
    ensure!(written == whole_lines, "{}", completed.stderr);
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
