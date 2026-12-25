use super::support::*;

pub fn operation_text<'a>(rows: &'a [Value], kind: &str) -> anyhow::Result<&'a str> {
    let row = record(rows, kind)?;
    assert_eq!(row["is_error"], false, "{row}");
    assert!(row["rpc_error"].is_null(), "{row}");
    row["text"].as_str().context("tool result lacks text")
}

pub fn cancel_joins(rows: &[Value]) -> anyhow::Result<Vec<Join>> {
    let mut joins = Vec::new();
    for kind in CANCEL_JOINS {
        for row in rows.iter().filter(|row| row["kind"] == kind) {
            joins.push(serde_json::from_value(row["payload"].clone())?);
        }
    }
    Ok(joins)
}

pub fn observed_cancel_labels(rows: &[Value]) -> Vec<String> {
    let mut labels: Vec<String> = cancel_joins(rows)
        .unwrap_or_default()
        .iter()
        .flat_map(|join| join.outcomes.iter().map(|outcome| outcome.label.clone()))
        .collect();
    labels.sort();
    labels
}

pub fn batch_tasks() -> Value {
    let tasks: Vec<Value> = REVIEW_TASKS
        .iter()
        .enumerate()
        .map(|(index, task)| json!({"label":format!("review-{}", index + 1),"task":task}))
        .chain(
            STREAM_TASKS
                .iter()
                .enumerate()
                .map(|(index, task)| json!({"label":format!("stream-{}", index + 1),"task":task})),
        )
        .collect();
    json!({"tasks":tasks})
}

pub fn stress_lead(world: &AcpcWorld) -> Scenario {
    let (mut lead, _, _) = orchestration_scenario(world, "lead", FakeVersion::V2, true);
    offer_native_auto_mode(&mut lead);
    let extract = (0..8)
        .map(|index| VarExtraction {
            pointer: format!("/delegated/{index}/handle"),
            save_as: format!("h{index}"),
        })
        .collect();
    let mut first = vec![Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: batch_tasks(),
        record_as: Some("delegated".into()),
        extract,
        ..McpCallStep::default()
    })];
    for task in REVIEW_TASKS.iter().chain(STREAM_TASKS.iter()) {
        first.push(Step::WaitFile {
            path: wp(world, &format!("streamed-{task}")),
            timeout_ms: Some(20_000),
        });
    }
    for task in REVIEW_TASKS {
        first.push(Step::WriteFile {
            path: wp(world, &format!("review-gate-{task}")),
            content: "go".into(),
        });
        first.push(Step::WaitFile {
            path: wp(world, &format!("review-emitted-{task}")),
            timeout_ms: Some(20_000),
        });
    }
    first.push(finish());
    let mut second = capture_join("reviews_join");
    for index in 0..3 {
        second.push(mcp(
            "cancel_subagent",
            json!({"handle":format!("{{{{var:h{index}}}}}")}),
            &format!("cancel_{index}"),
        ));
    }
    second.push(finish());
    let wave = |kind: &str| {
        let mut steps = capture_join(kind);
        steps.push(finish());
        script(None, steps)
    };
    lead.prompts = vec![
        script(Some(ROOT), first),
        script(None, second),
        wave("cancel_join_a"),
        wave("cancel_join_b"),
        wave("cancel_join_c"),
    ];
    lead
}

pub fn stress_worker(world: &AcpcWorld) -> Scenario {
    let (mut worker, _, _) = orchestration_scenario(world, "worker", FakeVersion::V2, false);
    worker.cancel.validate_notification = true;
    worker.prompts = vec![script(
        None,
        vec![
            Step::Chunks {
                pieces: vec![
                    "stream output alpha {{task}}".into(),
                    "stream output beta {{task}}".into(),
                ],
                message_id: None,
            },
            Step::WriteFile {
                path: wp(world, "streamed-{{task}}"),
                content: "streamed".into(),
            },
            Step::WaitFile {
                path: wp(world, "review-gate-{{task}}"),
                timeout_ms: Some(60_000),
            },
            Step::Permission(PermissionStep {
                id: "perm-{{task}}".into(),
                title: "review {{task}}".into(),
                command: Some("echo {{task}}".into()),
                no_wait: true,
                ..PermissionStep::default()
            }),
            Step::WriteFile {
                path: wp(world, "review-emitted-{{task}}"),
                content: "emitted".into(),
            },
            Step::WaitCancel,
            Step::Finish {
                stop_reason: Some("cancelled".into()),
            },
        ],
    )];
    worker
}

fn assert_cancellation_order(stderr: &str) -> anyhow::Result<()> {
    let position = |needle: &str| {
        stderr
            .find(needle)
            .with_context(|| format!("missing {needle:?} in stderr: {}", stderr))
    };
    let turn_cancel = position("Turn cancellation requested")?;
    for label in ["review-1", "review-2", "review-3"] {
        assert!(
            position(&format!("worker '{label}' cancelled"))? < turn_cancel,
            "{label} was not cancelled before the root cancellation"
        );
    }
    assert!(
        turn_cancel < position("worker 'stream-1' cancelled")?,
        "streaming workers were not cancelled through the root cascade"
    );
    Ok(())
}

fn assert_distinct_workers_cancelled(rows: &[Value]) -> anyhow::Result<()> {
    let delegated: DelegateOutput = serde_json::from_str(operation_text(rows, "delegated")?)?;
    assert_eq!(delegated.delegated.len(), 8);
    let mut handles: Vec<String> = delegated
        .delegated
        .iter()
        .map(|entry| entry.handle.clone())
        .collect();
    handles.sort();
    handles.dedup();
    assert_eq!(handles.len(), 8, "worker handles were not distinct");
    for index in 0..3 {
        let output: Value =
            serde_json::from_str(operation_text(rows, &format!("cancel_{index}"))?)?;
        assert_eq!(
            output["status"], "cancelled",
            "per-handle cancel did not report cancellation: {output}"
        );
    }
    Ok(())
}

fn assert_cancelled_outcomes_and_reviews(rows: &[Value]) -> anyhow::Result<()> {
    let joins = cancel_joins(rows)?;
    let mut cancelled_labels = Vec::new();
    for join in &joins {
        for outcome in &join.outcomes {
            assert_eq!(outcome.status, AssignmentOutcomeStatus::Cancelled);
            cancelled_labels.push(outcome.label.clone());
        }
        assert!(
            join.reviews.is_empty(),
            "review tickets were not withdrawn after cancellation: {join:?}"
        );
    }
    cancelled_labels.sort();
    assert_eq!(
        cancelled_labels,
        vec!["review-1", "review-2", "review-3"],
        "cancelled outcomes lost or duplicated"
    );
    let reviews: Join = serde_json::from_value(record(rows, "reviews_join")?["payload"].clone())?;
    assert!(
        !reviews.reviews.is_empty()
            && reviews.outcomes.is_empty()
            && reviews
                .reviews
                .iter()
                .all(|review| review.label.starts_with("review-")),
        "wake-up payload did not surface exactly the open review tickets: {reviews:?}"
    );
    Ok(())
}

#[tokio::test]
async fn eight_parallel_workers_cancel_mid_flight_reaping_everything() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = stress_lead(&world);
    let worker = stress_worker(&world);
    let (lead_log, lead_records, lead_pid) = role_paths(&world, "lead");
    let (worker_log, worker_records, worker_pid) = role_paths(&world, "worker");
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    auto_mode(&world).await?;
    let tmp_dir = world.path("tmpartifacts");
    std::fs::create_dir(&tmp_dir)?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .env("TMPDIR", &tmp_dir)
        .args([
            "--plain",
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ]);
    let mut session = CliSession::spawn_command(command)?;
    let cli_pid = session.pid();
    let id = session.wait_session_id(10).await?.to_string();
    session.send_line(ROOT).await?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    let mut observed = observed_cancel_labels(&read_jsonl(&lead_records));
    while observed != ["review-1", "review-2", "review-3"] && std::time::Instant::now() < deadline {
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        observed = observed_cancel_labels(&read_jsonl(&lead_records));
    }
    assert_eq!(
        observed,
        vec!["review-1", "review-2", "review-3"],
        "lead never observed the three per-handle cancelled outcomes; stderr: {}",
        session.stderr_so_far()
    );
    let prompt_rows = read_jsonl(&worker_records);
    let worker_pids = worker_pids(&prompt_rows);
    assert_eq!(
        worker_pids.len(),
        8,
        "expected eight distinct worker processes: {prompt_rows:?}"
    );
    let _ = nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(cli_pid as i32),
        nix::sys::signal::Signal::SIGINT,
    );
    for pid in &worker_pids {
        assert!(
            wait_for_pid_exit(*pid, 20).await,
            "worker process {pid} survived the root cancellation"
        );
    }
    session.close_stdin();
    let completed = session.wait_exit(15).await?;
    assert!(
        completed.success(),
        "cli did not exit cleanly after root cancellation: {}",
        completed.stderr
    );
    assert_reaped(&world, &tmp_dir).await;
    assert!(harness_is_closed(&lead_pid));
    assert!(harness_is_closed(&worker_pid));
    assert_cancellation_order(&completed.stderr)?;
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    assert_distinct_workers_cancelled(&rows)?;
    assert_cancelled_outcomes_and_reviews(&rows)?;
    let events = world.replay_events(&id, None).await;
    let terminals = terminal_subagent_updates(&events);
    let terminal_cancelled: std::collections::BTreeSet<&str> = terminals
        .iter()
        .filter(|update| update["tier"] == "worker" && update["state"]["stopReason"] == "cancelled")
        .filter_map(|update| update["sessionId"].as_str())
        .collect();
    assert_eq!(
        terminal_cancelled.len(),
        8,
        "expected eight terminal cancelled projections, saw {terminal_cancelled:?} in {events:?}"
    );
    Ok(())
}
