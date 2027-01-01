use super::support::*;

pub fn terminal_count(terminals: &[&Value], tier: &str, stop: &str) -> usize {
    terminals
        .iter()
        .filter(|update| update["tier"] == tier && update["state"]["stopReason"] == stop)
        .count()
}

pub fn nested_lead(world: &AcpcWorld) -> Scenario {
    let (mut lead, _, _) = orchestration_scenario(world, "lead", FakeVersion::V2, true);
    let mut second = capture_join("failure_join");
    second.push(text(MIDDLE_FINAL));
    second.push(finish());
    lead.prompts = vec![
        script(
            Some(MIDDLE_ROOT),
            vec![
                mcp(
                    "delegate",
                    json!({"tasks":[{"task":"coordinate the crash fixture","label":"coordinator"}]}),
                    "delegated",
                ),
                finish(),
            ],
        ),
        script(None, second),
    ];
    lead
}

pub fn nested_middle(world: &AcpcWorld) -> Scenario {
    let (mut middle, _, _) = orchestration_scenario(world, "middle", FakeVersion::V2, true);
    middle.prompts = vec![script(
        None,
        vec![
            Step::WriteFile {
                path: wp(world, "middle-started"),
                content: "middle".into(),
            },
            mcp(
                "delegate",
                json!({"tasks":[{"task":"leaf fixture work","label":"leaf"}]}),
                "middle_delegated",
            ),
            Step::WaitCancel,
            finish(),
        ],
    )];
    middle
}

pub fn nested_leaf(world: &AcpcWorld) -> Scenario {
    let (mut leaf, _, _) = orchestration_scenario(world, "worker", FakeVersion::V2, false);
    leaf.cancel.validate_notification = true;
    leaf.prompts = vec![script(
        None,
        vec![
            Step::WriteFile {
                path: wp(world, "leaf-started"),
                content: "leaf".into(),
            },
            Step::WaitCancel,
            Step::Finish {
                stop_reason: Some("cancelled".into()),
            },
        ],
    )];
    leaf
}

fn assert_middle_failure_reported(lead_rows: &[Value]) -> anyhow::Result<()> {
    let join: Join = serde_json::from_value(record(lead_rows, "failure_join")?["payload"].clone())?;
    assert_eq!(
        join.outcomes.len(),
        1,
        "middle crash did not produce exactly one outcome: {join:?}"
    );
    let outcome = &join.outcomes[0];
    assert_eq!(outcome.label, "coordinator");
    assert_eq!(outcome.status, AssignmentOutcomeStatus::Failed);
    assert!(
        outcome.report.contains("closed its output before shutdown"),
        "middle failure report missing connection detail: {outcome:?}"
    );
    assert!(join.complete, "join payload was not terminal: {join:?}");
    Ok(())
}

async fn kill_middle_whenever_its_leaf_runs(
    world: &AcpcWorld,
    session: &CliSession,
    middle_pid_path: &std::path::Path,
) -> anyhow::Result<Vec<u32>> {
    let leaf_started = world.path("leaf-started");
    let mut middle_pids = Vec::new();
    for _ in 0..2 {
        if let Err(error) = wait_for_file(&leaf_started, 20).await {
            panic!(
                "leaf never started: {error}\nstdout: {}\nstderr: {}",
                session.stdout_so_far(),
                session.stderr_so_far()
            );
        }
        std::fs::remove_file(&leaf_started)?;
        let middle_pid = read_pid(middle_pid_path).expect("middle pid file");
        nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(middle_pid as i32),
            nix::sys::signal::Signal::SIGKILL,
        )
        .expect("sigkill middle");
        middle_pids.push(middle_pid);
    }
    assert_ne!(
        middle_pids[0], middle_pids[1],
        "the middle was not started again"
    );
    Ok(middle_pids)
}

#[tokio::test]
async fn sigkill_middle_tier_cascades_cleanup_to_leaf_workers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = nested_lead(&world);
    let middle = nested_middle(&world);
    let leaf = nested_leaf(&world);
    let (lead_log, lead_records, _) = role_paths(&world, "lead");
    let (middle_log, _, middle_pid_path) = role_paths(&world, "middle");
    let (worker_log, worker_records, _) = role_paths(&world, "worker");
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &leaf, false);
    auto_mode(&world).await?;
    let workspace = world.workspace.display().to_string();
    let tmp_dir = world.path("tmpartifacts");
    std::fs::create_dir(&tmp_dir)?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .env("TMPDIR", &tmp_dir)
        .args([
            "--harness",
            "lead",
            "--cwd",
            &workspace,
            "--prompt",
            MIDDLE_ROOT,
            "--middle",
            "middle",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ]);
    let mut session = CliSession::spawn_command(command)?;
    let middle_pids =
        kill_middle_whenever_its_leaf_runs(&world, &session, &middle_pid_path).await?;
    if let Err(error) = session.wait_stdout(MIDDLE_FINAL, 1, 25).await {
        panic!(
            "lead never recovered: {error}\nstdout: {}\nstderr: {}",
            session.stdout_so_far(),
            session.stderr_so_far()
        );
    }
    session.close_stdin();
    let completed = session.wait_exit(15).await?;
    assert!(completed.success(), "lead run failed: {}", completed.stderr);
    for middle_pid in middle_pids {
        assert!(
            !process_alive(middle_pid),
            "sigkilled middle process still alive"
        );
    }
    let worker_rows = read_jsonl(&worker_records);
    let leaf_pids = worker_pids(&worker_rows);
    assert_eq!(
        leaf_pids.len(),
        2,
        "expected one leaf worker process for each start of the middle: {worker_rows:?}"
    );
    for leaf_pid in leaf_pids {
        assert!(
            !process_alive(leaf_pid),
            "leaf worker survived the middle tier crash"
        );
    }
    assert_reaped(&world, &tmp_dir).await;
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    assert_middle_failure_reported(&rows)?;
    let session_id = acpc_e2e::session_id_from_stderr(&completed.stderr).context("session id")?;
    let events = world.replay_events(&session_id, None).await;
    let terminals = terminal_subagent_updates(&events);
    assert_eq!(
        terminal_count(&terminals, "middle", "error"),
        1,
        "middle crash projection missing or duplicated: {events:?}"
    );
    assert_eq!(
        terminal_count(&terminals, "worker", "cancelled"),
        2,
        "leaf cancellation projection missing or duplicated: {events:?}"
    );
    Ok(())
}
