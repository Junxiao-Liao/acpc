pub mod message;
pub mod resume;

use acpc_e2e::acpc_world::{AcpcWorld, harness_is_closed};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths,
};
use acpc_protocol::events::Event;
use anyhow::Context;
use serde_json::{Value, json};

const TASK: &str = "inspect crash recovery";
const GUIDANCE: &str = "continue after the crash";
const PARTIAL: &str = "partial-progress-marker";
pub(super) const RECOVERED: &str = "recovered-worker-report";
pub(super) const FINAL: &str = "lead recovered the crashed worker";
const TIMEOUT_FINAL: &str = "lead observed the timeout";

pub(super) fn join_capture(kind: &str, pointer: &str, save_as: &str) -> Vec<Step> {
    vec![
        Step::GoOnWhenEveryAgentReported,
        Step::ExpectPromptContains {
            text: "ACPC SUBAGENT UPDATE".into(),
        },
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: pointer.into(),
            save_as: save_as.into(),
        }),
        Step::Record {
            kind: kind.into(),
            data: json!({"payload":format!("{{{{var:{save_as}}}}}")}),
        },
    ]
}

pub(super) fn never_released(world: &AcpcWorld) -> Step {
    Step::WaitFile {
        path: world.path("never-written").display().to_string(),
        timeout_ms: None,
    }
}

fn recovery_lead(world: &AcpcWorld, gate: &std::path::Path) -> Scenario {
    let (mut lead, _, _) = orchestration_scenario(world, "lead", FakeVersion::V2, true);
    let mut second = join_capture("failed_outcome", "/outcomes/0", "failed_outcome");
    second.insert(
        1,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes/0/handle".into(),
            save_as: "resume_handle".into(),
        }),
    );
    second.extend([
        Step::WriteFile {
            path: gate.display().to_string(),
            content: "resume".into(),
        },
        Step::McpCall(McpCallStep {
            tool: "delegate".into(),
            arguments: json!({
                "tasks":[{
                    "label":"helper",
                    "task":GUIDANCE,
                    "resume_handle":"{{var:resume_handle}}",
                }],
            }),
            record_as: Some("resume_delegate".into()),
            ..McpCallStep::default()
        }),
        finish(),
    ]);
    let mut third = join_capture("resumed_outcome", "/outcomes/0", "resumed_outcome");
    third.extend([text(FINAL), finish()]);
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("coordinate crash recovery".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"label":"helper","task":TASK}]}),
                    record_as: Some("initial_delegate".into()),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: second,
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: third,
        },
    ];
    lead
}

fn recovery_worker(world: &AcpcWorld, gate: &std::path::Path) -> Scenario {
    let (mut worker, _, _) = orchestration_scenario(world, "worker", FakeVersion::V2, false);
    worker.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Update {
                update: json!({
                    "sessionUpdate":"tool_call",
                    "toolCallId":"write-note",
                    "title":"write recovery note",
                    "status":"in_progress",
                    "rawInput":{"path":"recovery-note.txt"},
                }),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate":"tool_call_update",
                    "toolCallId":"write-note",
                    "status":"completed",
                }),
            },
            text(PARTIAL),
            Step::ExitIfFileMissing {
                path: gate.display().to_string(),
                code: 9,
            },
            text(RECOVERED),
            finish(),
        ],
    }];
    worker
}

pub async fn assignment_rows(data_dir: &std::path::Path) -> anyhow::Result<Vec<Value>> {
    let connection = db::connect(data_dir).await?;
    let rows = connection
        .query(
            "SELECT handle, session_id, parent_scope, tier, harness_id, native_session_id, task_text, attempt, status, failure_kind, last_summary, outcome_consumed, ended_at_ms FROM subagent_assignments ORDER BY created_at_ms, handle",
            (),
        )
        .await?;
    let mut result = Vec::new();
    for row in rows {
        result.push(json!({
            "handle": row.get::<String>(0)?,
            "session_id": row.get::<String>(1)?,
            "parent_scope": row.get::<String>(2)?,
            "tier": row.get::<String>(3)?,
            "harness_id": row.get::<String>(4)?,
            "native_session_id": row.get::<Option<String>>(5)?,
            "task_text": row.get::<String>(6)?,
            "attempt": row.get::<i64>(7)?,
            "status": row.get::<String>(8)?,
            "failure_kind": row.get::<Option<String>>(9)?,
            "last_summary": row.get::<Option<String>>(10)?,
            "outcome_consumed": row.get::<i64>(11)?,
            "ended_at_ms": row.get::<Option<i64>>(12)?,
        }));
    }
    Ok(result)
}

pub(super) fn recorded_payload(rows: &[Value], kind: &str) -> anyhow::Result<Value> {
    rows.iter()
        .find(|row| row["kind"].as_str() == Some(kind))
        .map(|row| row["payload"].clone())
        .with_context(|| format!("missing recorded {kind}"))
}

fn everything_told_to_attempt(rows: &[Value], attempt: usize) -> anyhow::Result<String> {
    let of_attempt = |kind: &str| {
        rows.iter()
            .filter(|row| row["kind"].as_str() == Some(kind))
            .nth(attempt - 1)
            .with_context(|| format!("missing {kind} of attempt {attempt}"))
    };
    Ok(format!(
        "{}\n{}",
        of_attempt("session_new")?["system_text"]
            .as_str()
            .unwrap_or_default(),
        of_attempt("prompt")?["text"].as_str().unwrap_or_default()
    ))
}

#[tokio::test]
async fn crashed_worker_resumes_through_soft_semantic_handoff() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("resume-gate");
    let (lead, lead_log, lead_records) = {
        let scenario = recovery_lead(&world, &gate);
        let (_, log, records) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
        (scenario, log, records)
    };
    let (worker, worker_log, worker_records) = {
        let scenario = recovery_worker(&world, &gate);
        let (_, log, records) = orchestration_scenario(&world, "worker", FakeVersion::V2, false);
        (scenario, log, records)
    };
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "coordinate crash recovery",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_eq!(completed.stdout.trim(), FINAL);
    assert_logs_clean(&[lead_log, worker_log]);

    let lead_rows = read_jsonl(&lead_records);
    let failed = recorded_payload(&lead_rows, "failed_outcome")?;
    assert_eq!(failed["status"], "failed");
    assert_eq!(failed["resumable"], true, "{failed}");
    assert!(
        matches!(failed["failure_kind"].as_str(), Some("harness_lost")),
        "{failed}"
    );
    let handle = failed["handle"].as_str().context("missing crash handle")?;
    assert_eq!(handle, "helper");
    let report = failed["report"].as_str().unwrap_or_default();
    assert!(report.contains(PARTIAL), "{report}");
    let instruction = failed["resume_instruction"].as_str().unwrap_or_default();
    assert!(instruction.contains("resume_handle"), "{failed}");
    assert!(instruction.contains(handle), "{failed}");
    let resumed = recorded_payload(&lead_rows, "resumed_outcome")?;
    assert_eq!(resumed["handle"], handle);
    assert_eq!(resumed["status"], "done");
    assert!(
        resumed["report"]
            .as_str()
            .unwrap_or_default()
            .contains(RECOVERED),
        "{resumed}"
    );

    let worker_rows = read_jsonl(&worker_records);
    let prompts: Vec<&Value> = worker_rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("prompt"))
        .collect();
    assert_eq!(prompts.len(), 3, "{worker_rows:?}");
    assert_ne!(prompts[0]["pid"], prompts[1]["pid"]);
    assert_ne!(prompts[1]["pid"], prompts[2]["pid"]);
    let progress = "write recovery note [completed]";
    for (attempt, markers) in [
        (2, [TASK, PARTIAL, progress].as_slice()),
        (3, [TASK, GUIDANCE, PARTIAL, progress].as_slice()),
    ] {
        let told = everything_told_to_attempt(&worker_rows, attempt)?;
        for marker in markers {
            assert!(
                told.contains(marker),
                "attempt {attempt} was not told {marker:?}: {told}"
            );
        }
    }

    let session = completed.session_id().context("missing logical session")?;
    let assignments = assignment_rows(&world.data_dir).await?;
    assert_eq!(assignments.len(), 1, "{assignments:?}");
    let assignment = &assignments[0];
    assert_eq!(assignment["handle"], handle);
    assert_eq!(assignment["session_id"], session);
    assert_eq!(assignment["parent_scope"], session);
    assert_eq!(assignment["tier"], "worker");
    assert_eq!(assignment["harness_id"], "worker");
    assert_eq!(assignment["task_text"], TASK);
    assert_eq!(assignment["attempt"], 3);
    assert_eq!(assignment["status"], "completed");
    assert_eq!(assignment["outcome_consumed"], 1);
    assert!(
        assignment["last_summary"]
            .as_str()
            .is_some_and(|summary| summary.contains(RECOVERED)),
        "{assignment}"
    );
    assert!(
        assignment["native_session_id"]
            .as_str()
            .is_some_and(|value| !value.is_empty()),
        "{assignment}"
    );
    assert!(assignment["ended_at_ms"].is_number(), "{assignment}");
    Ok(())
}

fn timeout_lead(world: &AcpcWorld) -> Scenario {
    let (mut lead, _, _) = orchestration_scenario(world, "lead", FakeVersion::V2, true);
    let mut join = join_capture("timeout_outcome", "/outcomes/0", "timeout_outcome");
    join.extend([text(TIMEOUT_FINAL), finish()]);
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("coordinate a wedged worker".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({
                        "tasks":[{
                            "label":"wedged",
                            "task":"wait too long",
                            "timeout_secs":1,
                        }],
                    }),
                    record_as: Some("timeout_delegate".into()),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: join,
        },
    ];
    lead
}

#[tokio::test]
async fn wedged_worker_times_out_as_classified_resumable_failure() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (lead, lead_log, lead_records) = {
        let scenario = timeout_lead(&world);
        let (_, log, records) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
        (scenario, log, records)
    };
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    worker.prompts = vec![PromptScript {
        expect_text: Some("wait too long".into()),
        ack: None,
        steps: vec![never_released(&world), text("too late"), finish()],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "coordinate a wedged worker",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_eq!(completed.stdout.trim(), TIMEOUT_FINAL);
    assert_logs_clean(&[lead_log, worker_log]);
    let outcome = recorded_payload(&read_jsonl(&lead_records), "timeout_outcome")?;
    assert_eq!(outcome["status"], "failed");
    assert_eq!(outcome["failure_kind"], "timed_out");
    assert_eq!(outcome["resumable"], true, "{outcome}");
    let report = outcome["report"].as_str().unwrap_or_default();
    assert!(
        report.contains("timed_out") || report.contains("timed out"),
        "{report}"
    );
    assert!(harness_is_closed(&role_paths(&world, "worker").2));
    let assignments = assignment_rows(&world.data_dir).await?;
    assert_eq!(assignments.len(), 1, "{assignments:?}");
    assert_eq!(assignments[0]["handle"], "wedged");
    assert_eq!(assignments[0]["status"], "failed");
    assert_eq!(assignments[0]["failure_kind"], "timed_out");
    assert_eq!(assignments[0]["attempt"], 1);
    assert_eq!(assignments[0]["outcome_consumed"], 1);
    assert!(
        assignments[0]["last_summary"]
            .as_str()
            .is_some_and(|summary| summary.contains("timed_out") || summary.contains("timed out")),
        "{assignments:?}"
    );
    Ok(())
}

#[tokio::test]
async fn sparse_state_compacts_hundreds_of_terminal_subagents() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = db::open_store(&world.data_dir).await?;
    let session = uuid::Uuid::new_v4();
    store
        .create(
            session,
            world.workspace.to_str().context("workspace is not UTF-8")?,
        )
        .await?;
    let scope = session.to_string();
    let mut events = Vec::new();
    for index in 0..320 {
        events.push(Event::OrchestrationUpdate {
            session_id: scope.clone(),
            update: json!({
                "sessionUpdate":"subagent_update",
                "sessionId":format!("worker-{index}"),
                "title":format!("worker {index}"),
                "state":{"state":"idle","stopReason":"completed"},
            }),
        });
    }
    events.push(Event::OrchestrationUpdate {
        session_id: scope.clone(),
        update: json!({
            "sessionUpdate":"subagent_update",
            "sessionId":"active-worker",
            "title":"active worker",
            "state":{"state":"running"},
        }),
    });
    store.append_batch(session, events).await?;
    for turn in 0..12 {
        let later_turn = vec![
            Event::PromptSubmitted {
                text: format!("later turn {turn}"),
                turn_id: None,
                source_turn_id: None,
                steered: false,
                research: None,
            },
            Event::PromptFinished { turn_id: None },
        ];
        store.append_batch(session, later_turn).await?;
    }
    let page = store.history_page(session, None).await?;
    assert!(
        page.state.len() <= 256,
        "sparse state was not compacted: {}",
        page.state.len()
    );
    let kept = |worker: &str, state: &str| {
        page.state.iter().any(|event| match &event.event {
            Event::OrchestrationUpdate { update, .. } => {
                update["sessionUpdate"] == "subagent_update"
                    && update["sessionId"] == worker
                    && update["state"]["state"] == state
            }
            _ => false,
        })
    };
    assert!(kept("active-worker", "running"), "running worker dropped");
    assert!(kept("worker-319", "idle"), "newest finished worker dropped");
    assert!(!kept("worker-0", "idle"), "oldest finished worker kept");
    Ok(())
}
