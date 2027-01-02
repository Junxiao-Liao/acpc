use std::time::Duration;

use acpc_e2e::waiting::LONGEST_WAIT;

use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths,
};
use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed},
    fake_acp_spec::{
        ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Step, VarExtraction, finish,
        text,
    },
};
use acpc_protocol::orchestration::{
    AssignmentLifecycle, AssignmentOutcomeStatus, CancelSubagentOutput, DelegateOutput,
    SubagentOutcome,
};
use anyhow::Context;
use serde_json::{Value, json};
use tokio::{
    io::AsyncWriteExt,
    net::TcpListener,
    time::{sleep, timeout},
};

fn cancel_lead_prompts(
    arrived: &std::path::Path,
    requested: &std::path::Path,
    returned: &std::path::Path,
) -> Vec<PromptScript> {
    vec![
        PromptScript {
            expect_text: Some("cancel while opening".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"label":"helper","task":"must never be sent"}]}),
                    record_as: Some("delegate".into()),
                    extract: vec![VarExtraction {
                        pointer: "/delegated/0/handle".into(),
                        save_as: "handle".into(),
                    }],
                    ..McpCallStep::default()
                }),
                Step::WaitFile {
                    path: arrived.display().to_string(),
                    timeout_ms: Some(5_000),
                },
                Step::WriteFile {
                    path: requested.display().to_string(),
                    content: "cancel".into(),
                },
                Step::McpCall(McpCallStep {
                    tool: "cancel_subagent".into(),
                    arguments: json!({"handle":"{{var:handle}}"}),
                    record_as: Some("cancel".into()),
                    ..McpCallStep::default()
                }),
                Step::WriteFile {
                    path: returned.display().to_string(),
                    content: "returned".into(),
                },
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::GoOnWhenEveryAgentReported,
                Step::ExtractPrompt(ExtractPromptStep {
                    pointer: "/".into(),
                    save_as: "join".into(),
                }),
                Step::Record {
                    kind: "join".into(),
                    data: json!({"payload":"{{var:join}}"}),
                },
                text("startup cancellation complete"),
                finish(),
            ],
        },
    ]
}

fn assert_worker_started_then_cancelled(replay: &[Value], handle: &str) {
    let states: Vec<_> = replay
        .iter()
        .filter(|row| {
            row["kind"] == "orchestration_update"
                && row["update"]["sessionUpdate"] == "subagent_update"
                && row["update"]["sessionId"] == handle
        })
        .map(|row| &row["update"]["state"])
        .collect();
    assert_eq!(states.len(), 2, "{states:?}");
    assert_eq!(states[0]["state"], "running");
    assert_eq!(states[1]["state"], "idle");
    assert_eq!(states[1]["stopReason"], "cancelled");
}

#[tokio::test]
async fn cancellation_during_session_open_never_prompts_the_worker() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    let requested = world.path("cancel-requested");
    let arrived = world.path("session-new-arrived");
    let returned = world.path("cancel-returned");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = cancel_lead_prompts(&arrived, &requested, &returned);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.session_new_gate = Some(listener.local_addr()?);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let cli = world.prompt_extra(
        "lead",
        "cancel while opening",
        &["--worker", "worker", "--allow-automated-workers"],
    );
    let gate = async {
        let (mut stream, _) = timeout(LONGEST_WAIT, listener.accept())
            .await
            .context("worker did not reach session/new")??;
        assert!(
            read_jsonl(&worker_records)
                .iter()
                .any(|row| row["kind"] == "session_new")
        );
        std::fs::write(&arrived, [])?;
        timeout(LONGEST_WAIT, async {
            while !requested.exists() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .context("lead failed to request cancellation while startup was held")?;
        let premature = timeout(Duration::from_millis(1500), async {
            while !returned.exists() {
                sleep(Duration::from_millis(10)).await;
            }
        })
        .await;
        assert!(
            premature.is_err(),
            "cancel returned while the worker was still opening"
        );
        stream.write_u8(1).await?;
        Ok::<_, anyhow::Error>(())
    };
    let (completed, released) = tokio::join!(cli, gate);
    released?;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "startup cancellation complete");
    assert!(returned.exists());
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    let operation = |kind: &str| -> anyhow::Result<&str> {
        let mut records = rows.iter().filter(|row| row["kind"] == kind);
        let record = records.next().with_context(|| format!("missing {kind}"))?;
        assert!(records.next().is_none(), "duplicate {kind}: {rows:?}");
        assert_eq!(record["is_error"], false);
        assert!(record["rpc_error"].is_null());
        record["text"].as_str().context("tool result has no text")
    };
    let delegate: DelegateOutput = serde_json::from_str(operation("delegate")?)?;
    assert_eq!(delegate.delegated.len(), 1);
    let child = &delegate.delegated[0];
    assert_eq!(child.state, AssignmentLifecycle::Starting);
    let cancel: CancelSubagentOutput = serde_json::from_str(operation("cancel")?)?;
    assert_eq!(cancel.handle, child.handle);
    assert_eq!(cancel.state, AssignmentLifecycle::Cancelled);
    let joins: Vec<_> = rows.iter().filter(|row| row["kind"] == "join").collect();
    assert_eq!(joins.len(), 1);
    let payload = &joins[0]["payload"];
    assert_eq!(payload["complete"], true);
    let outcomes: Vec<SubagentOutcome> = serde_json::from_value(payload["outcomes"].clone())?;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].handle, child.handle);
    assert_eq!(outcomes[0].status, AssignmentOutcomeStatus::Cancelled);
    let worker = read_jsonl(&worker_records);
    assert_eq!(
        worker
            .iter()
            .filter(|row| row["kind"] == "session_new")
            .count(),
        1
    );
    assert!(!worker.iter().any(|row| row["kind"] == "prompt"));
    assert!(harness_is_closed(&role_paths(&world, "worker").2));
    let id = completed.session_id().context("missing logical id")?;
    let replay = world.replay_events(&id, None).await;
    assert_worker_started_then_cancelled(&replay, &child.handle);
    Ok(())
}
