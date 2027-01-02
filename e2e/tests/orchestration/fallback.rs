use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{ExtractPromptStep, FakeVersion, PromptScript, Step, finish, text};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, prompt_file,
    read_jsonl, role_paths, simple_join_worker,
};
use acpc_protocol::orchestration::{
    AssignmentLifecycle, AssignmentOutcomeStatus, CancelSubagentOutput, DelegateOutput,
    SubagentOutcome,
};
use anyhow::Context;
use serde_json::{Value, json};

fn capture_prompt(marker: &str, kind: &str) -> Vec<Step> {
    vec![
        Step::ExpectPromptContains {
            text: marker.into(),
        },
        Step::GoOnWhenEveryAgentReported,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/".into(),
            save_as: "payload".into(),
        }),
        Step::Record {
            kind: kind.into(),
            data: json!({"payload":"{{var:payload}}"}),
        },
    ]
}

#[tokio::test]
async fn fallback_delegates_asynchronously_and_delivers_one_join() {
    let world = AcpcWorld::new();
    let gate = world.path("worker-gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    let mut results = capture_prompt("ACPC SUBAGENT OPERATION RESULTS", "results");
    results.push(Step::WriteFile {
        path: gate.display().to_string(),
        content: "release".into(),
    });
    results.push(finish());
    let mut join = capture_prompt("ACPC SUBAGENT UPDATE", "join");
    join.push(Step::ExpectPromptContains {
        text: prompt_file("delegation/join_next_complete.md")
            .trim()
            .to_owned(),
    });
    join.extend([text("final fallback answer"), finish()]);
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("root task".into()),
            ack: None,
            steps: vec![
                text(
                    "```acpc-delegate\n{\"action\":\"delegate\",\"tasks\":[{\"label\":\"helper\",\"task\":\"describe the fixture\"}]}\n```",
                ),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: results,
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: join,
        },
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![simple_join_worker(&gate)];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "root task",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(
        completed.success(),
        "fallback orchestration failed: {}\nlead: {}\nworker: {}",
        completed.stderr,
        std::fs::read_to_string(&lead_log).unwrap_or_default(),
        std::fs::read_to_string(&worker_log).unwrap_or_default()
    );
    assert_eq!(completed.stdout, "final fallback answer");
    let session_id = completed.session_id().expect("logical session ID");
    let events = world.replay_events(&session_id, None).await;
    assert!(!events.is_empty(), "fallback turn was not persisted");
    assert!(
        !events
            .iter()
            .any(|event| event.to_string().contains("```acpc-delegate")),
        "raw delegation directive leaked into canonical history"
    );
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    let payloads: Vec<_> = rows
        .iter()
        .filter(|row| matches!(row["kind"].as_str(), Some("results" | "join")))
        .collect();
    assert_eq!(
        payloads.len(),
        2,
        "expected one result and one terminal join: {rows:?}"
    );
    let result = &payloads[0]["payload"][0];
    assert_eq!(payloads[0]["kind"], "results");
    assert_eq!(result["ok"], true);
    let child = &result["result"]["delegated"][0];
    assert_eq!(child["handle"], "helper");
    let outcomes = payloads[1]["payload"]["outcomes"]
        .as_array()
        .expect("join outcomes");
    assert_eq!(payloads[1]["kind"], "join");
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0]["handle"], child["handle"]);
    assert_eq!(outcomes[0]["status"], "done");
    assert_eq!(outcomes[0]["report"], "describe the fixture answer");
    let worker = read_jsonl(&worker_records);
    assert_eq!(
        worker.iter().filter(|row| row["kind"] == "prompt").count(),
        1
    );
}

fn fallback_cancel_lead_prompts(ready: &std::path::Path, final_text: &str) -> Vec<PromptScript> {
    let mut cancel = capture_prompt("ACPC SUBAGENT OPERATION RESULTS", "delegated");
    cancel.extend([
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/0/result/delegated/0/handle".into(),
            save_as: "handle".into(),
        }),
        Step::WaitFile {
            path: ready.display().to_string(),
            timeout_ms: Some(5_000),
        },
        text("```acpc-delegate\n{\"action\":\"cancel\",\"handle\":\"{{var:handle}}\"}\n```"),
        finish(),
    ]);
    let mut settled = capture_prompt("ACPC SUBAGENT OPERATION RESULTS", "cancelled");
    settled.push(finish());
    let mut joined = capture_prompt("ACPC SUBAGENT UPDATE", "joined");
    joined.extend([text(final_text), finish()]);
    vec![
        PromptScript {
            expect_text: Some("cancel from fallback".into()),
            ack: None,
            steps: vec![
                text(
                    "```acpc-delegate\n{\"action\":\"delegate\",\"tasks\":[{\"label\":\"helper\",\"task\":\"hold fixture work\"}]}\n```",
                ),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: cancel,
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: settled,
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: joined,
        },
    ]
}

fn assert_cancelled_operations(rows: &[Value]) -> anyhow::Result<()> {
    let envelopes: Vec<_> = rows
        .iter()
        .filter(|row| {
            matches!(
                row["kind"].as_str(),
                Some("delegated" | "cancelled" | "joined")
            )
        })
        .collect();
    assert_eq!(
        envelopes
            .iter()
            .map(|row| row["kind"].as_str())
            .collect::<Vec<_>>(),
        [Some("delegated"), Some("cancelled"), Some("joined")]
    );
    let operation = |index: usize| -> anyhow::Result<_> {
        let payload = envelopes[index]["payload"]
            .as_array()
            .context("operation results must be an array")?;
        assert_eq!(payload.len(), 1);
        assert_eq!(payload[0]["ok"], true, "{payload:?}");
        Ok(&payload[0]["result"])
    };
    let delegated: DelegateOutput = serde_json::from_value(operation(0)?.clone())?;
    let cancelled: CancelSubagentOutput = serde_json::from_value(operation(1)?.clone())?;
    assert_eq!(delegated.delegated.len(), 1);
    assert_eq!(cancelled.handle, delegated.delegated[0].handle);
    assert_eq!(cancelled.state, AssignmentLifecycle::Cancelled);
    let joined = &envelopes[2]["payload"];
    assert_eq!(joined["complete"], true);
    let outcomes: Vec<SubagentOutcome> = serde_json::from_value(joined["outcomes"].clone())?;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].handle, cancelled.handle);
    assert_eq!(outcomes[0].status, AssignmentOutcomeStatus::Cancelled);
    Ok(())
}

fn assert_single_cancelled_worker(replay: &[Value]) {
    let terminal: Vec<_> = replay
        .iter()
        .filter(|row| {
            row["kind"] == "orchestration_update"
                && row["update"]["sessionUpdate"] == "subagent_update"
                && row["update"]["title"] == "helper"
                && row["update"]["state"]["stopReason"] == "cancelled"
        })
        .collect();
    assert_eq!(terminal.len(), 1, "{replay:?}");
    assert!(
        !replay
            .iter()
            .any(|row| row.to_string().contains("```acpc-delegate"))
    );
}

#[tokio::test]
async fn fallback_cancel_reaps_running_worker_and_joins_once() -> anyhow::Result<()> {
    const TASK: &str = "hold fixture work";
    const FINAL: &str = "lead finished after fallback cancellation";
    let world = AcpcWorld::new();
    let ready = world.path("worker-ready");
    let gate = world.path("worker-must-not-pass");
    let (mut lead, lead_log, lead_records) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    lead.prompts = fallback_cancel_lead_prompts(&ready, FINAL);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    let mut held = simple_join_worker(&gate);
    held.expect_text = Some(TASK.to_owned());
    held.steps.insert(
        0,
        Step::WriteFile {
            path: ready.display().to_string(),
            content: "prompt received".into(),
        },
    );
    worker.prompts = vec![held];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "cancel from fallback",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, FINAL);
    assert_eq!(std::fs::read_to_string(&ready)?, "prompt received");
    assert!(!gate.exists());
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    assert_eq!(rows.iter().filter(|row| row["kind"] == "prompt").count(), 4);
    assert_cancelled_operations(&rows)?;
    let worker = read_jsonl(&worker_records);
    let requests: Vec<_> = worker
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .collect();
    assert_eq!(requests.len(), 1);
    assert_eq!(requests[0]["text"], TASK);
    assert!(acpc_e2e::acpc_world::harness_is_closed(
        &role_paths(&world, "worker").2
    ));
    let id = completed
        .session_id()
        .context("missing logical session ID")?;
    let replay = world.replay_events(&id, None).await;
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    assert_single_cancelled_worker(&replay);
    Ok(())
}

#[tokio::test]
async fn the_last_character_of_a_message_stands_before_the_next_tool_call() -> anyhow::Result<()> {
    const SENTENCE: &str = "I look at `parser`";
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    lead.prompts = vec![PromptScript {
        expect_text: Some("root task".into()),
        ack: None,
        steps: vec![
            text(SENTENCE),
            Step::Update {
                update: json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "read-1",
                    "title": "Read the parser",
                    "status": "completed",
                }),
            },
            text("It is short."),
            finish(),
        ],
    }];
    let (worker, worker_log, _) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "root task",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "{}", completed.stderr);
    let session_id = completed.session_id().context("logical session ID")?;
    let updates: Vec<Value> = world
        .replay_events(&session_id, None)
        .await
        .into_iter()
        .map(|event| event["update"].clone())
        .collect();
    let shown_before_the_call = updates
        .iter()
        .take_while(|update| update["sessionUpdate"] != "tool_call")
        .filter_map(|update| update["content"]["text"].as_str())
        .collect::<String>();
    assert_eq!(shown_before_the_call, SENTENCE);
    assert_eq!(completed.stdout, format!("{SENTENCE}\nIt is short."));
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}

fn says_delegation(payload: &str) -> Vec<Step> {
    vec![text(format!("```acpc-delegate\n{payload}\n```")), finish()]
}

fn next_prompt(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

async fn answer_of_lead(rounds: Vec<Vec<Step>>) -> acpc_e2e::acpc_world::Completed {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    lead.prompts = rounds.into_iter().map(next_prompt).collect();
    let (worker, ..) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra("lead", "root task", &["--worker", "worker"])
        .await;
    assert_logs_clean(&[lead_log]);
    completed
}

#[tokio::test]
async fn any_number_of_readable_delegations_is_carried_out() {
    let unknown_handle = r#"{"action":"cancel","handle":"nobody"}"#;
    let rounds = std::iter::repeat_with(|| says_delegation(unknown_handle))
        .take(20)
        .chain([vec![text("after twenty rounds"), finish()]])
        .collect();
    let completed = answer_of_lead(rounds).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, "after twenty rounds");
}

#[tokio::test]
async fn the_third_unreadable_delegation_in_a_row_ends_the_turn_with_its_text() {
    let unreadable = |said: &str| {
        let mut steps = vec![text(said)];
        steps.extend(says_delegation("{not json"));
        steps
    };
    let rounds = vec![unreadable("one "), unreadable("two "), unreadable("three ")];
    let completed = answer_of_lead(rounds).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert!(completed.stdout.contains("three"), "{}", completed.stdout);
}
