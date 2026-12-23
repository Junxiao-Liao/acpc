#![cfg(unix)]

mod orchestration_support;

use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed, run_capture},
    fake_acp_spec::{
        ExtractPromptStep, FakeVersion, McpCallStep, PermissionStep, PromptScript, Scenario, Step,
        VarExtraction, finish, text,
    },
    interactive::wait_for_file,
    process::{CliSession, wait_for_pid_exit},
    process_alive,
};
use acpc_protocol::orchestration::{
    AssignmentOutcomeStatus, DelegateOutput, SubagentOutcome, SubagentReview,
};
use anyhow::Context;
use orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, read_jsonl,
    role_paths,
};
use serde::Deserialize;
use serde_json::{Value, json};

const ROOT: &str = "orchestrate the stress fixture";
const MIDDLE_ROOT: &str = "coordinate the nested stress fixture";
const MIDDLE_FINAL: &str = "lead survived the middle crash";
const SCAVENGE_ROOT: &str = "hold the scavenging fixture open";
const REVIEW_TASKS: [&str; 3] = ["reviewtask1", "reviewtask2", "reviewtask3"];
const STREAM_TASKS: [&str; 5] = [
    "streamtask1",
    "streamtask2",
    "streamtask3",
    "streamtask4",
    "streamtask5",
];
const CANCEL_JOINS: [&str; 3] = ["cancel_join_a", "cancel_join_b", "cancel_join_c"];

#[derive(Debug, Deserialize)]
struct Join {
    outcomes: Vec<SubagentOutcome>,
    reviews: Vec<SubagentReview>,
    complete: bool,
}

fn wp(world: &AcpcWorld, name: &str) -> String {
    world.path(name).display().to_string()
}

fn script(expected: Option<&str>, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: expected.map(str::to_owned),
        ack: None,
        steps,
    }
}

fn record<'a>(rows: &'a [Value], kind: &str) -> anyhow::Result<&'a Value> {
    let mut matching = rows.iter().filter(|row| row["kind"] == kind);
    let first = matching
        .next()
        .with_context(|| format!("missing fixture record {kind}"))?;
    assert!(
        matching.next().is_none(),
        "duplicate fixture record for {kind}: {rows:?}"
    );
    Ok(first)
}

fn operation_text<'a>(rows: &'a [Value], kind: &str) -> anyhow::Result<&'a str> {
    let row = record(rows, kind)?;
    assert_eq!(row["is_error"], false, "{row}");
    assert!(row["rpc_error"].is_null(), "{row}");
    row["text"].as_str().context("tool result lacks text")
}

fn cancel_joins(rows: &[Value]) -> anyhow::Result<Vec<Join>> {
    let mut joins = Vec::new();
    for kind in CANCEL_JOINS {
        for row in rows.iter().filter(|row| row["kind"] == kind) {
            joins.push(serde_json::from_value(row["payload"].clone())?);
        }
    }
    Ok(joins)
}

fn observed_cancel_labels(rows: &[Value]) -> Vec<String> {
    let mut labels: Vec<String> = cancel_joins(rows)
        .unwrap_or_default()
        .iter()
        .flat_map(|join| join.outcomes.iter().map(|outcome| outcome.label.clone()))
        .collect();
    labels.sort();
    labels
}

fn capture_join(kind: &str) -> Vec<Step> {
    vec![
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/".into(),
            save_as: "join".into(),
        }),
        Step::Record {
            kind: kind.into(),
            data: json!({"payload":"{{var:join}}"}),
        },
    ]
}

fn tmp_leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map_or(Vec::new(), |entries| {
        entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    })
}

fn batch_tasks() -> Value {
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

fn mcp(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: tool.into(),
        arguments,
        record_as: Some(record_as.into()),
        ..McpCallStep::default()
    })
}

fn stress_lead(world: &AcpcWorld) -> Scenario {
    let (mut lead, _, _) = orchestration_scenario(world, "lead", FakeVersion::V2, true);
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

fn stress_worker(world: &AcpcWorld) -> Scenario {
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

fn live_environ_pids(needle: &str) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_string_lossy().parse::<u32>().ok())
        .filter(|pid| *pid != std::process::id())
        .filter(|pid| {
            std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|environ| {
                environ
                    .windows(needle.len())
                    .any(|window| window == needle.as_bytes())
            })
        })
        .collect()
}

async fn wait_no_environ_pids(needle: &str, timeout_secs: u64) -> Vec<u32> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);
    loop {
        let pids = live_environ_pids(needle);
        if pids.is_empty() || std::time::Instant::now() >= deadline {
            return pids;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}

fn worker_pids(rows: &[Value]) -> Vec<u32> {
    let mut pids: Vec<u32> = rows
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["pid"].as_u64().map(|pid| pid as u32))
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}

fn terminal_subagent_updates(events: &[Value]) -> Vec<&Value> {
    events
        .iter()
        .filter(|event| {
            event["kind"] == "orchestration_update"
                && event["update"]["sessionUpdate"] == "subagent_update"
                && event["update"]["state"]["stopReason"].is_string()
        })
        .map(|event| &event["update"])
        .collect()
}

async fn assert_reaped(world: &AcpcWorld, tmp_dir: &Path) {
    let orphans = wait_no_environ_pids(&wp(world, "worker.jsonl"), 5).await;
    assert!(
        orphans.is_empty(),
        "orphaned harness processes survived: {orphans:?}"
    );
    let leftovers = tmp_leftovers(tmp_dir);
    assert!(
        leftovers.is_empty(),
        "socket and shim temp artifacts leaked: {leftovers:?}"
    );
}

fn terminal_count(terminals: &[&Value], tier: &str, stop: &str) -> usize {
    terminals
        .iter()
        .filter(|update| update["tier"] == tier && update["state"]["stopReason"] == stop)
        .count()
}

fn read_pid(path: &Path) -> anyhow::Result<u32> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("missing pid file {}", path.display()))?;
    text.trim()
        .parse::<u32>()
        .with_context(|| format!("invalid pid file contents {text:?}"))
}

async fn auto_mode(world: &AcpcWorld) -> anyhow::Result<()> {
    let store = LocalEventStore::open(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "auto".to_owned();
    store.save_settings(&settings).await?;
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
    let position = |needle: &str| {
        completed
            .stderr
            .find(needle)
            .with_context(|| format!("missing {needle:?} in stderr: {}", completed.stderr))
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
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    let delegated: DelegateOutput = serde_json::from_str(operation_text(&rows, "delegated")?)?;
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
            serde_json::from_str(operation_text(&rows, &format!("cancel_{index}"))?)?;
        assert_eq!(
            output["status"], "cancelled",
            "per-handle cancel did not report cancellation: {output}"
        );
    }
    let joins = cancel_joins(&rows)?;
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
    let reviews: Join = serde_json::from_value(record(&rows, "reviews_join")?["payload"].clone())?;
    assert!(
        !reviews.reviews.is_empty()
            && reviews.outcomes.is_empty()
            && reviews
                .reviews
                .iter()
                .all(|review| review.label.starts_with("review-")),
        "wake-up payload did not surface exactly the open review tickets: {reviews:?}"
    );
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

fn nested_lead(world: &AcpcWorld) -> Scenario {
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
                    json!({"task":"coordinate the crash fixture","label":"coordinator"}),
                    "delegated",
                ),
                finish(),
            ],
        ),
        script(None, second),
    ];
    lead
}

fn nested_middle(world: &AcpcWorld) -> Scenario {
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
                json!({"task":"leaf fixture work","label":"leaf"}),
                "middle_delegated",
            ),
            Step::WaitCancel,
            finish(),
        ],
    )];
    middle
}

fn nested_leaf(world: &AcpcWorld) -> Scenario {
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
    let leaf_started = world.path("leaf-started");
    if let Err(error) = wait_for_file(&leaf_started, 20).await {
        panic!(
            "leaf never started: {error}\nstdout: {}\nstderr: {}",
            session.stdout_so_far(),
            session.stderr_so_far()
        );
    }
    let middle_pid = read_pid(&middle_pid_path).expect("middle pid file");
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(middle_pid as i32),
        nix::sys::signal::Signal::SIGKILL,
    )
    .expect("sigkill middle");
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
    assert!(
        !process_alive(middle_pid),
        "sigkilled middle process still alive"
    );
    let worker_rows = read_jsonl(&worker_records);
    let leaf_pids = worker_pids(&worker_rows);
    assert_eq!(
        leaf_pids.len(),
        1,
        "expected exactly one leaf worker process: {worker_rows:?}"
    );
    assert!(
        !process_alive(leaf_pids[0]),
        "leaf worker survived the middle tier crash"
    );
    assert_reaped(&world, &tmp_dir).await;
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    let join: Join = serde_json::from_value(record(&rows, "failure_join")?["payload"].clone())?;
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
        1,
        "leaf cancellation projection missing or duplicated: {events:?}"
    );
    Ok(())
}

fn artifact_entries(tmp_dir: &Path, prefix: &str) -> Vec<String> {
    let mut matching: Vec<String> = tmp_leftovers(tmp_dir)
        .into_iter()
        .filter(|name| name.starts_with(prefix))
        .collect();
    matching.sort();
    matching
}

fn pid_tag(tmp_dir: &Path, name: &str) -> Option<u32> {
    let contents = std::fs::read_to_string(tmp_dir.join(name).join("pid")).ok()?;
    contents.strip_suffix('\n')?.parse::<u32>().ok()
}

async fn wait_for_artifacts(tmp_dir: &Path) -> anyhow::Result<(Vec<String>, Vec<String>)> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let shims = artifact_entries(tmp_dir, "acpc-worker-bin-");
        let sockets = artifact_entries(tmp_dir, "acpc-subagent-");
        let tagged = shims
            .iter()
            .chain(sockets.iter())
            .all(|name| pid_tag(tmp_dir, name).is_some());
        if !shims.is_empty() && !sockets.is_empty() && tagged {
            return Ok((shims, sockets));
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!(
                "timed out waiting for ipc temp artifacts: {:?}",
                tmp_leftovers(tmp_dir)
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

async fn run_scavenger(world: &AcpcWorld, tmp_dir: &Path) -> acpc_e2e::acpc_world::Completed {
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .env("TMPDIR", tmp_dir)
        .env("ACPC_SCAVENGE_GRACE_MS", "0")
        .args([
            "--harness",
            "lead",
            "--cwd",
            &workspace,
            "--prompt",
            "ping",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ]);
    run_capture(&mut command, 15).await
}

fn scavenger_world() -> AcpcWorld {
    let world = AcpcWorld::new();
    let (mut lead, _, _) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![script(Some("ping"), vec![text("pong\n"), finish()])];
    let (worker, _, _) = orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    world
}

#[tokio::test]
async fn sigkill_orphans_scavenged_while_live_artifacts_survive() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    lead.prompts = vec![script(
        Some(SCAVENGE_ROOT),
        vec![
            Step::WaitFile {
                path: wp(&world, "never-written-scavenge-gate"),
                timeout_ms: Some(120_000),
            },
            finish(),
        ],
    )];
    let (worker, worker_log, _) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let (_, _, lead_pid) = role_paths(&world, "lead");
    let tmp_dir = world.path("tmpartifacts");
    std::fs::create_dir(&tmp_dir)?;
    let workspace = world.workspace.display().to_string();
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
            SCAVENGE_ROOT,
            "--worker",
            "worker",
            "--allow-automated-workers",
        ]);
    let session = CliSession::spawn_command(command)?;
    let cli_pid = session.pid();
    let (shims, sockets) = wait_for_artifacts(&tmp_dir).await?;
    for name in shims.iter().chain(sockets.iter()) {
        assert_eq!(
            pid_tag(&tmp_dir, name),
            Some(cli_pid),
            "artifact {name} is not tagged with the owning process id"
        );
    }
    let scavenger = scavenger_world();
    let first = run_scavenger(&scavenger, &tmp_dir).await;
    assert!(
        first.success(),
        "first scavenging invocation failed: {}",
        first.stderr
    );
    for name in shims.iter().chain(sockets.iter()) {
        assert!(
            tmp_dir.join(name).is_dir(),
            "live artifact {name} was scavenged while its owner process is alive"
        );
    }
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(cli_pid as i32),
        nix::sys::signal::Signal::SIGKILL,
    )
    .expect("sigkill cli");
    let completed = session.wait_exit(10).await?;
    assert!(
        !completed.success(),
        "sigkilled cli unexpectedly reported success"
    );
    assert!(
        wait_for_pid_exit(cli_pid, 5).await,
        "sigkilled cli process is still alive"
    );
    let harness_pid = read_pid(&lead_pid).expect("lead pid file");
    assert!(
        wait_for_pid_exit(harness_pid, 5).await,
        "lead harness process {harness_pid} survived the cli sigkill"
    );
    let second = run_scavenger(&scavenger, &tmp_dir).await;
    assert!(
        second.success(),
        "second scavenging invocation failed: {}",
        second.stderr
    );
    let leftover_shims = artifact_entries(&tmp_dir, "acpc-worker-bin-");
    let leftover_sockets = artifact_entries(&tmp_dir, "acpc-subagent-");
    assert!(
        leftover_shims.is_empty() && leftover_sockets.is_empty(),
        "orphaned temp artifacts were not scavenged: shims={leftover_shims:?} sockets={leftover_sockets:?} all={:?}",
        tmp_leftovers(&tmp_dir)
    );
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}
