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
    type_prompt(&pty, "tidy up").await?;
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
    pty.write(b"\x04")?;
    pty.wait_exit(8).await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
