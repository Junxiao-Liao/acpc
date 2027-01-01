use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    AttachScript, ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Step, finish, text,
};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use anyhow::Context;
use serde_json::{Value, json};

use crate::recovery::{FINAL, join_capture, recorded_payload};

fn assert_handle_spawn_seq(events: &[Value], handle: &str) {
    let seqs: Vec<u64> = events
        .iter()
        .filter(|event| {
            event["kind"] == "orchestration_update"
                && (event["update"]["sessionId"] == handle
                    || event["update"]["recipientSessionId"] == handle)
        })
        .filter_map(|event| event["update"]["spawn_seq"].as_u64())
        .collect();
    assert!(!seqs.is_empty());
    assert!(seqs.iter().all(|seq| *seq == 1), "{seqs:?}");
}

fn recorded_json(rows: &[Value], kind: &str) -> anyhow::Result<Value> {
    let text = rows
        .iter()
        .find(|row| row["kind"] == kind)
        .and_then(|row| row["text"].as_str())
        .with_context(|| format!("missing {kind} record"))?;
    Ok(serde_json::from_str(text)?)
}

fn running_message_lead_prompts(
    started: &std::path::Path,
    release: &std::path::Path,
) -> Vec<PromptScript> {
    let mut join = join_capture("outcome", "/outcomes/0", "outcome");
    join.extend([text(FINAL), finish()]);
    vec![
        PromptScript {
            expect_text: Some("message running".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"label":"helper","task":"first part"}]}),
                    record_as: Some("delegated".into()),
                    ..McpCallStep::default()
                }),
                Step::WaitFile {
                    path: started.display().to_string(),
                    timeout_ms: Some(10_000),
                },
                Step::McpCall(McpCallStep {
                    tool: "message_subagent".into(),
                    arguments: json!({"handle":"helper","message":"also add footer"}),
                    record_as: Some("messaged".into()),
                    ..McpCallStep::default()
                }),
                Step::WriteFile {
                    path: release.display().to_string(),
                    content: "go".into(),
                },
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: join,
        },
    ]
}

fn continue_finished_lead_prompts() -> Vec<PromptScript> {
    let mut second = join_capture("first_outcome", "/outcomes/0", "first_outcome");
    second.insert(
        1,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes/0/handle".into(),
            save_as: "handle".into(),
        }),
    );
    second.extend([
        Step::McpCall(McpCallStep {
            tool: "message_subagent".into(),
            arguments: json!({"handle":"{{var:handle}}","message":"second pass"}),
            record_as: Some("continued".into()),
            ..McpCallStep::default()
        }),
        finish(),
    ]);
    let mut third = join_capture("second_outcome", "/outcomes/0", "second_outcome");
    third.extend([text(FINAL), finish()]);
    vec![
        PromptScript {
            expect_text: Some("continue finished".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"label":"helper","task":"first pass"}]}),
                    record_as: Some("delegated".into()),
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
    ]
}

#[tokio::test]
async fn message_subagent_delivers_to_running_worker_without_cancelling() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let started = world.path("running-worker-started");
    let release = world.path("running-worker-release");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = running_message_lead_prompts(&started, &release);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompt_at_most_once = false;
    worker.prompts = vec![
        PromptScript {
            expect_text: Some("first part".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: started.display().to_string(),
                    content: "started".into(),
                },
                Step::WaitFile {
                    path: release.display().to_string(),
                    timeout_ms: Some(10_000),
                },
                text("part one done"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::ExpectPromptContains {
                    text: "also add footer".into(),
                },
                text("part one plus footer"),
                finish(),
            ],
        },
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "message running",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    assert_eq!(
        recorded_json(&lead_rows, "messaged")?,
        json!({"handle":"helper","status":"delivered"})
    );
    let outcome = recorded_payload(&lead_rows, "outcome")?;
    assert_eq!(outcome["handle"], "helper");
    assert_eq!(outcome["status"], "done");
    assert!(
        outcome["report"]
            .as_str()
            .is_some_and(|report| report.contains("part one plus footer")),
        "{outcome}"
    );
    let worker_rows = read_jsonl(&worker_records);
    let count = |kind: &str| worker_rows.iter().filter(|row| row["kind"] == kind).count();
    assert_eq!(count("session_new"), 1);
    assert_eq!(count("prompt"), 2);
    let session = completed.session_id().context("missing session id")?;
    assert_handle_spawn_seq(&world.replay_events(&session, None).await, "helper");
    Ok(())
}

#[tokio::test]
async fn message_subagent_rescues_inflight_or_idle_steer_into_follow_up() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let started = world.path("steer-worker-started");
    let release = world.path("steer-worker-release");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = running_message_lead_prompts(&started, &release);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    worker.prompt_at_most_once = false;
    worker.capabilities.mid_turn_steer = true;
    worker.steer.accept = false;
    worker.steer.response_delay_ms = 250;
    worker.prompts = vec![
        PromptScript {
            expect_text: Some("first part".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: started.display().to_string(),
                    content: "started".into(),
                },
                Step::WaitSteer { count: Some(1) },
                text("part one done"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::ExpectPromptContains {
                    text: "also add footer".into(),
                },
                text("part one plus footer"),
                finish(),
            ],
        },
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "message running",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    assert_eq!(
        recorded_json(&lead_rows, "messaged")?,
        json!({"handle":"helper","status":"delivered"})
    );
    let outcome = recorded_payload(&lead_rows, "outcome")?;
    assert_eq!(outcome["handle"], "helper");
    assert_eq!(outcome["status"], "done");
    assert!(
        outcome["report"]
            .as_str()
            .is_some_and(|report| report.contains("part one plus footer")),
        "{outcome}"
    );
    let worker_rows = read_jsonl(&worker_records);
    let count = |kind: &str| worker_rows.iter().filter(|row| row["kind"] == kind).count();
    assert_eq!(count("session_new"), 1);
    assert_eq!(count("prompt"), 2);
    let session = completed.session_id().context("missing session id")?;
    assert_handle_spawn_seq(&world.replay_events(&session, None).await, "helper");
    Ok(())
}

#[tokio::test]
async fn message_subagent_continues_finished_worker_via_native_resume() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = continue_finished_lead_prompts();
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.session_id = "done-worker-native-1".into();
    worker.capabilities.load = true;
    worker.attach = Some(AttachScript {
        expect_session_id: Some("done-worker-native-1".into()),
        steps: vec![finish()],
        ..AttachScript::default()
    });
    worker.prompts_by_task.insert(
        "first pass".into(),
        vec![PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![text("first pass done"), finish()],
        }],
    );
    worker.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::ExpectPromptContains {
                text: "second pass".into(),
            },
            text("second pass done"),
            finish(),
        ],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "continue finished",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    let first = recorded_payload(&lead_rows, "first_outcome")?;
    assert_eq!(first["handle"], "helper");
    assert_eq!(first["status"], "done");
    assert_eq!(
        recorded_json(&lead_rows, "continued")?,
        json!({"handle":"helper","status":"continued"})
    );
    let second_outcome = recorded_payload(&lead_rows, "second_outcome")?;
    assert_eq!(second_outcome["handle"], "helper");
    assert_eq!(second_outcome["status"], "done");
    assert_eq!(second_outcome["report"], "second pass done");
    let worker_rows = read_jsonl(&worker_records);
    let count = |kind: &str| worker_rows.iter().filter(|row| row["kind"] == kind).count();
    assert_eq!(count("session_new"), 1, "{worker_rows:?}");
    assert_eq!(count("session_attach"), 1, "{worker_rows:?}");
    let session = completed.session_id().context("missing session id")?;
    assert_handle_spawn_seq(&world.replay_events(&session, None).await, "helper");
    Ok(())
}
