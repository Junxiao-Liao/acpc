use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    AttachScript, ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Step, finish, text,
};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use anyhow::Context;
use serde_json::{Value, json};

use crate::recovery::{
    FINAL, RECOVERED, assignment_rows, join_capture, never_released, recorded_payload,
};

fn timeout_resume_lead_prompts(
    gate: &std::path::Path,
    native_resume: Option<bool>,
) -> Vec<PromptScript> {
    let mut item = json!({
        "resume_handle":"{{var:handle}}",
        "task":"finish after timeout",
    });
    if let Some(value) = native_resume {
        item["native_resume"] = json!(value);
    }
    let resume_args = json!({ "tasks": [item] });
    let mut second = join_capture("timed_out", "/outcomes/0", "timed_out");
    second.insert(
        1,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes/0/handle".into(),
            save_as: "handle".into(),
        }),
    );
    second.extend([
        Step::WriteFile {
            path: gate.display().to_string(),
            content: "go".into(),
        },
        Step::McpCall(McpCallStep {
            tool: "delegate".into(),
            arguments: resume_args,
            record_as: Some("resumed_delegate".into()),
            ..McpCallStep::default()
        }),
        finish(),
    ]);
    let mut third = join_capture("resumed", "/outcomes/0", "resumed");
    third.extend([text(FINAL), finish()]);
    vec![
        PromptScript {
            expect_text: Some("test resume default".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({
                        "tasks":[{
                            "label":"Impl LH UI",
                            "task":"slow then fast",
                            "timeout_secs":5,
                        }],
                    }),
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
    ]
}

async fn run_timeout_then_resume(
    native_resume: Option<bool>,
) -> anyhow::Result<(Vec<Value>, Vec<Value>, Vec<Value>)> {
    let world = AcpcWorld::new();
    let gate = world.path("resume-mode-gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = timeout_resume_lead_prompts(&gate, native_resume);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.session_id = "worker-native-1".into();
    worker.capabilities.load = true;
    worker.attach = Some(AttachScript {
        expect_session_id: Some("worker-native-1".into()),
        steps: vec![finish()],
        ..AttachScript::default()
    });
    worker.prompts_by_task.insert(
        "slow then fast".into(),
        vec![PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![never_released(&world), text("too late"), finish()],
        }],
    );
    worker.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text(RECOVERED), finish()],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "test resume default",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_logs_clean(&[lead_log, worker_log]);
    let session = completed.session_id().context("missing session id")?;
    let events = world.replay_events(&session, None).await;
    Ok((
        read_jsonl(&lead_records),
        read_jsonl(&worker_records),
        events,
    ))
}

#[tokio::test]
async fn readable_handles_deduplicate_labels_and_unlabeled_tasks() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    let mut join = join_capture("batch_outcomes", "/outcomes", "batch_outcomes");
    join.extend([text(FINAL), finish()]);
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("batch handles".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({
                        "tasks":[
                            {"label":"Impl LH UI","task":"first"},
                            {"label":"impl_lh_ui","task":"second"},
                            {"task":"third"},
                        ]
                    }),
                    record_as: Some("batch_delegate".into()),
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
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text(RECOVERED), finish()],
    }];
    worker.repeat_last_prompt = true;
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "batch handles",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = assignment_rows(&world.data_dir).await?;
    let mut handles: Vec<&str> = rows
        .iter()
        .filter_map(|row| row["handle"].as_str())
        .collect();
    handles.sort_unstable();
    assert_eq!(handles, ["impl-lh-ui", "impl-lh-ui-2", "worker-3"]);
    let lead_rows = read_jsonl(&lead_records);
    let outcomes = recorded_payload(&lead_rows, "batch_outcomes")?;
    assert_eq!(outcomes.as_array().map(Vec::len), Some(3));
    Ok(())
}

#[tokio::test]
async fn resume_defaults_to_native_and_preserves_spawn_seq() -> anyhow::Result<()> {
    let (lead_rows, worker_rows, events) = Box::pin(run_timeout_then_resume(None)).await?;
    let timed_out = recorded_payload(&lead_rows, "timed_out")?;
    assert_eq!(timed_out["handle"], "impl-lh-ui");
    let resumed = recorded_payload(&lead_rows, "resumed")?;
    assert_eq!(resumed["handle"], "impl-lh-ui");
    assert_eq!(resumed["status"], "done");
    let count = |kind: &str| worker_rows.iter().filter(|row| row["kind"] == kind).count();
    assert_eq!(count("session_new"), 1, "{worker_rows:?}");
    assert_eq!(count("session_attach"), 1, "{worker_rows:?}");
    let seqs: Vec<u64> = events
        .iter()
        .filter(|event| {
            event["kind"] == "orchestration_update"
                && (event["update"]["sessionId"] == "impl-lh-ui"
                    || event["update"]["recipientSessionId"] == "impl-lh-ui"
                    || event["update"]["senderSessionId"] == "impl-lh-ui")
        })
        .filter_map(|event| event["update"]["spawn_seq"].as_u64())
        .collect();
    assert!(!seqs.is_empty());
    assert!(seqs.iter().all(|seq| *seq == 1), "{seqs:?}");
    Ok(())
}

#[tokio::test]
async fn the_native_resume_argument_of_older_leads_changes_nothing() -> anyhow::Result<()> {
    let (lead_rows, worker_rows, events) = Box::pin(run_timeout_then_resume(Some(false))).await?;
    assert_eq!(
        recorded_payload(&lead_rows, "resumed")?["handle"],
        "impl-lh-ui"
    );
    let count = |kind: &str| worker_rows.iter().filter(|row| row["kind"] == kind).count();
    assert_eq!(count("session_new"), 1, "{worker_rows:?}");
    assert_eq!(count("session_attach"), 1, "{worker_rows:?}");
    let seqs: Vec<u64> = events
        .iter()
        .filter(|event| {
            event["kind"] == "orchestration_update" && event["update"]["sessionId"] == "impl-lh-ui"
        })
        .filter_map(|event| event["update"]["spawn_seq"].as_u64())
        .collect();
    assert!(!seqs.is_empty());
    assert!(seqs.iter().all(|seq| *seq == 1), "{seqs:?}");
    Ok(())
}

fn markdown_update_lead_prompts(gate: &std::path::Path) -> Vec<PromptScript> {
    let mut second = join_capture("first_timeout", "/outcomes/0", "first_timeout");
    second.insert(
        1,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes/0/handle".into(),
            save_as: "handle".into(),
        }),
    );
    second.extend([
        Step::WriteFile {
            path: gate.display().to_string(),
            content: "attempt-2".into(),
        },
        Step::McpCall(McpCallStep {
            tool: "delegate".into(),
            arguments: json!({
                "tasks":[{
                    "resume_handle":"{{var:handle}}",
                    "timeout_secs":5,
                }],
            }),
            record_as: Some("resumed_delegate".into()),
            ..McpCallStep::default()
        }),
        finish(),
    ]);
    let mut third = join_capture("second_timeout", "/outcomes/0", "second_timeout");
    third.extend([text(FINAL), finish()]);
    vec![
        PromptScript {
            expect_text: Some("test markdown update".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({
                        "tasks":[{
                            "label":"helper",
                            "task":"long work",
                            "timeout_secs":5,
                        }],
                    }),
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
    ]
}

fn assert_markdown_updates(updates: &[&str]) -> anyhow::Result<()> {
    assert_eq!(updates.len(), 2, "{updates:?}");
    for update in updates {
        assert!(
            update.starts_with("ACPC SUBAGENT UPDATE\n\n## Outcomes\n\n### `helper` ("),
            "{update}"
        );
        for forbidden in [
            "\"outcomes\"",
            "\"reviews\":[]",
            "\"still_running\":[]",
            "\"complete\":",
            "## Pending Reviews",
            "## Still Running",
            "\\n#### Done before it stopped",
        ] {
            assert!(!update.contains(forbidden), "{forbidden} in {update}");
        }
        let resume_line = update
            .lines()
            .find(|line| line.starts_with("Resume: "))
            .context("missing concise resume line")?;
        assert!(resume_line.len() <= 120, "{resume_line}");
        assert!(
            resume_line.contains("`resume_handle: \"helper\"`"),
            "{resume_line}"
        );
        assert!(
            update.contains("\n#### Done before it stopped\n"),
            "{update}"
        );
    }
    let second_update = updates[1];
    assert_eq!(
        second_update.matches("Done before it stopped").count(),
        1,
        "{second_update}"
    );
    assert_eq!(
        second_update.matches("Paths/commands:").count(),
        1,
        "{second_update}"
    );
    assert_eq!(
        second_update.matches("Last assistant output:").count(),
        1,
        "{second_update}"
    );
    assert!(
        second_update.contains("Last assistant output: attempt one partial"),
        "{second_update}"
    );
    Ok(())
}

#[tokio::test]
async fn subagent_update_uses_markdown_and_cancellation_digest_does_not_nest() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let gate = world.path("second-attempt-gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = markdown_update_lead_prompts(&gate);
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task.insert(
        "long work".into(),
        vec![PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::Update {
                    update: json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":"write-ui",
                        "title":"write ui file",
                        "status":"completed",
                        "rawInput":{"path":"src/ui.rs"},
                    }),
                },
                text("attempt one partial"),
                never_released(&world),
                finish(),
            ],
        }],
    );
    worker.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![never_released(&world), finish()],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "test markdown update",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead failed: {completed:?}");
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    let updates: Vec<&str> = lead_rows
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str())
        .filter(|text| text.starts_with("ACPC SUBAGENT UPDATE"))
        .collect();
    assert_markdown_updates(&updates)
}
