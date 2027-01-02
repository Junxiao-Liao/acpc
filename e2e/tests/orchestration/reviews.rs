use acpc_core::LocalEventStore;
use acpc_e2e::orchestration_support::{
    assert_logs_clean, offer_native_auto_mode, orchestration_scenario, read_jsonl, role_paths,
};
use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed},
    fake_acp_spec::{
        ElicitStep, ExtractPromptStep, FakeVersion, McpCallStep, PermissionStep, PromptScript,
        Step, finish, text,
    },
    process::CliSession,
};
use acpc_protocol::orchestration::{
    AssignmentLifecycle, AssignmentOutcomeStatus, DelegateOutput, ReviewResolutionOutput,
    ReviewResolutionStatus, SubagentDescriptor, SubagentOutcome, SubagentReview,
    SubagentReviewKind,
};
use anyhow::Context;
use serde::Deserialize;
use serde_json::{Value, json};

const ROOT: &str = "try the review fixture";
const TASK: &str = "request project details";
const PERMISSION: &str = "Run fixture command";
const QUESTION: &str = "Choose a fixture color";
const ANSWER: &str = "worker received both decisions";
const FINAL: &str = "lead finished after both reviews";

#[derive(Deserialize)]
struct Join {
    outcomes: Vec<SubagentOutcome>,
    reviews: Vec<SubagentReview>,
    still_running: Vec<SubagentDescriptor>,
    complete: bool,
}

fn capture_review(kind: &str) -> Vec<Step> {
    vec![
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/reviews/0/ticket".into(),
            save_as: "ticket".into(),
        }),
        Step::GoOnWhenEveryAgentReported,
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

fn resolve(kind: &str, response: &Value, expect_error: bool) -> Step {
    Step::McpCall(McpCallStep {
        tool: "resolve_subagent_review".into(),
        arguments: json!({"ticket":"{{var:ticket}}","response":response}),
        record_as: Some(kind.into()),
        expect_error,
        ..McpCallStep::default()
    })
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

fn operation_text<'a>(rows: &'a [Value], kind: &str, is_error: bool) -> anyhow::Result<&'a str> {
    let row = record(rows, kind)?;
    assert_eq!(row["is_error"], is_error, "{row}");
    assert!(row["rpc_error"].is_null(), "{row}");
    row["text"].as_str().context("tool result lacks text")
}

fn pending_review(join: &Join, handle: &str) -> anyhow::Result<SubagentReview> {
    assert!(!join.complete);
    assert!(join.outcomes.is_empty());
    assert_eq!(join.still_running.len(), 1);
    assert_eq!(join.still_running[0].handle, handle);
    assert_eq!(
        join.still_running[0].state,
        AssignmentLifecycle::WaitingForReview
    );
    assert_eq!(join.reviews.len(), 1);
    let review = &join.reviews[0];
    assert_eq!(review.handle, handle);
    assert_eq!(review.label, "helper");
    assert!(!review.ticket.is_empty());
    Ok(review.clone())
}

fn pending_permission(rows: &[Value], handle: &str) -> anyhow::Result<SubagentReview> {
    let permission: Join =
        serde_json::from_value(record(rows, "permission_join")?["payload"].clone())?;
    let permission = pending_review(&permission, handle)?;
    assert_eq!(permission.kind, SubagentReviewKind::Permission);
    assert_eq!(permission.title, PERMISSION);
    assert_eq!(
        permission.allowed_decisions,
        ["allow_once", "deny", "escalate", "cancel"]
    );
    assert!(permission.answer_schema.is_none());
    Ok(permission)
}

fn pending_question(
    rows: &[Value],
    handle: &str,
    schema: &Value,
) -> anyhow::Result<SubagentReview> {
    let question: Join = serde_json::from_value(record(rows, "question_join")?["payload"].clone())?;
    let question = pending_review(&question, handle)?;
    assert_eq!(question.kind, SubagentReviewKind::Question);
    assert_eq!(question.title, QUESTION);
    assert_eq!(
        question.allowed_decisions,
        ["answer", "deny", "escalate", "cancel"]
    );
    assert_eq!(question.answer_schema.as_ref(), Some(schema));
    Ok(question)
}

fn assert_terminal_join(rows: &[Value], handle: &str) -> anyhow::Result<()> {
    let terminal: Join = serde_json::from_value(record(rows, "terminal_join")?["payload"].clone())?;
    assert!(terminal.complete && terminal.reviews.is_empty() && terminal.still_running.is_empty());
    assert_eq!(terminal.outcomes.len(), 1);
    let outcome = &terminal.outcomes[0];
    assert_eq!(outcome.handle, handle);
    assert_eq!(outcome.status, AssignmentOutcomeStatus::Done);
    assert_eq!(outcome.report, ANSWER);
    Ok(())
}

async fn assert_review_resolution(
    world: &AcpcWorld,
    lead_records: &std::path::Path,
    worker_records: &std::path::Path,
    schema: &Value,
    session_id: &str,
) -> anyhow::Result<()> {
    let rows = read_jsonl(lead_records);
    let delegated: DelegateOutput =
        serde_json::from_str(operation_text(&rows, "delegated", false)?)?;
    assert_eq!(delegated.delegated.len(), 1);
    let handle = &delegated.delegated[0].handle;
    let permission = pending_permission(&rows, handle)?;
    let question = pending_question(&rows, handle, schema)?;
    assert_ne!(permission.ticket, question.ticket);
    for (kind, ticket) in [
        ("permission_resolved", &permission.ticket),
        ("question_resolved", &question.ticket),
    ] {
        let resolved: ReviewResolutionOutput =
            serde_json::from_str(operation_text(&rows, kind, false)?)?;
        assert_eq!(&resolved.ticket, ticket);
        assert_eq!(resolved.status, ReviewResolutionStatus::Resolved);
    }
    assert!(operation_text(&rows, "permission_duplicate", true)?.contains("not pending"));
    assert!(operation_text(&rows, "question_wrong_decision", true)?.contains("not allowed"));
    assert!(operation_text(&rows, "question_invalid_answer", true)?.contains("field 'choice'"));
    assert_terminal_join(&rows, handle)?;
    assert_eq!(rows.iter().filter(|row| row["kind"] == "prompt").count(), 4);
    let worker = read_jsonl(worker_records);
    assert_eq!(record(&worker, "prompt")?["text"], TASK);
    assert!(harness_is_closed(&role_paths(world, "worker").2));
    let replay = world.replay_events(session_id, None).await;
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    assert!(
        !replay.iter().any(|row| matches!(
            row["kind"].as_str(),
            Some(
                "permission_requested"
                    | "permission_resolved"
                    | "elicitation_requested"
                    | "elicitation_resolved"
            )
        )),
        "parent-handled reviews appeared as user decisions: {replay:?}"
    );
    Ok(())
}

fn permission_review_steps() -> Vec<Step> {
    let mut steps = capture_review("permission_join");
    steps.extend([
        resolve(
            "permission_resolved",
            &json!({"decision":"allow_once"}),
            false,
        ),
        resolve(
            "permission_duplicate",
            &json!({"decision":"allow_once"}),
            true,
        ),
        finish(),
    ]);
    steps
}

fn question_review_steps() -> Vec<Step> {
    let mut steps = capture_review("question_join");
    steps.extend([
        resolve(
            "question_wrong_decision",
            &json!({"decision":"allow_once"}),
            true,
        ),
        resolve(
            "question_invalid_answer",
            &json!({"decision":"answer","content":{"choice":"green"}}),
            true,
        ),
        resolve(
            "question_resolved",
            &json!({"decision":"answer","content":{"choice":"blue"}}),
            false,
        ),
        finish(),
    ]);
    steps
}

#[tokio::test]
async fn auto_worker_permission_and_typed_question_resolve_at_the_parent() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let schema = json!({"type":"object","properties":{"choice":{"type":"string","enum":["blue","red"]}},"required":["choice"]});
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    offer_native_auto_mode(&mut lead);
    lead.prompts = vec![
        script(
            Some(ROOT),
            vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"task":TASK,"label":"helper"}]}),
                    record_as: Some("delegated".into()),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        ),
        script(None, permission_review_steps()),
        script(None, question_review_steps()),
        script(
            None,
            vec![
                Step::GoOnWhenEveryAgentReported,
                Step::ExtractPrompt(ExtractPromptStep {
                    pointer: "/".into(),
                    save_as: "join".into(),
                }),
                Step::Record {
                    kind: "terminal_join".into(),
                    data: json!({"payload":"{{var:join}}"}),
                },
                text(FINAL),
                finish(),
            ],
        ),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    worker.reject_unmatched_responses = true;
    worker.prompts = vec![script(
        Some(TASK),
        vec![
            Step::Permission(PermissionStep {
                id: "worker-permission".into(),
                title: PERMISSION.into(),
                command: Some("echo fixture".into()),
                expect_outcome: Some("selected".into()),
                expect_option_id: Some("once".into()),
                ..PermissionStep::default()
            }),
            Step::Elicit(ElicitStep {
                id: "worker-question".into(),
                mode: "form".into(),
                message: QUESTION.into(),
                requested_schema: Some(schema.clone()),
                expect_action: Some("accept".into()),
                expect_content: Some(json!({"choice":"blue"})),
                ..ElicitStep::default()
            }),
            text(ANSWER),
            finish(),
        ],
    )];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let store = LocalEventStore::open(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "auto".to_owned();
    store.save_settings(&settings).await?;
    drop(store);
    let mut command = world.command();
    command.current_dir(&world.workspace).args([
        "--plain",
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--allow-automated-workers",
    ]);
    let mut session = CliSession::spawn_command(command)?;
    let id = session.wait_session_id(10).await?.to_string();
    session.send_line(ROOT).await?;
    session.wait_stdout(FINAL, 1, 12).await?;
    let completed = session.wait_exit(10).await?;
    assert!(
        completed.success(),
        "lead did not exit cleanly: {}",
        completed.stderr
    );
    assert_logs_clean(&[lead_log, worker_log]);
    assert_review_resolution(&world, &lead_records, &worker_records, &schema, &id).await?;
    Ok(())
}

#[tokio::test]
async fn plain_manual_worker_approval_keeps_origin_and_resolves_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![
        script(
            Some(ROOT),
            vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"task":TASK,"label":"helper"}]}),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        ),
        script(
            None,
            vec![
                Step::ExpectPromptContains {
                    text: ANSWER.into(),
                },
                text(FINAL),
                finish(),
            ],
        ),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.reject_unmatched_responses = true;
    worker.prompts = vec![script(
        Some(TASK),
        vec![
            Step::Permission(PermissionStep {
                id: "manual-worker-permission".into(),
                title: PERMISSION.into(),
                command: Some("echo fixture".into()),
                expect_outcome: Some("selected".into()),
                expect_option_id: Some("once".into()),
                ..PermissionStep::default()
            }),
            text(ANSWER),
            finish(),
        ],
    )];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    acpc_e2e::db_fixtures::set_approval_mode(&world.data_dir, "manual").await?;
    let mut command = world.command();
    command.current_dir(&world.workspace).args([
        "--plain",
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--allow-automated-workers",
    ]);
    let mut cli = CliSession::spawn_command(command)?;
    let root = cli.wait_session_id(10).await?.to_string();
    cli.send_line(ROOT).await?;
    let marker = format!("Approval: {PERMISSION}");
    cli.wait_stderr(&marker, 1, 10).await?;
    cli.send_line("/approve").await?;
    cli.wait_stdout(FINAL, 1, 10).await?;
    let completed = cli.wait_exit(10).await?;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stderr.matches(&marker).count(), 1);
    assert_logs_clean(&[lead_log, worker_log]);
    assert!(harness_is_closed(&role_paths(&world, "worker").2));
    let replay = world.replay_events(&root, None).await;
    let request = record(&replay, "permission_requested")?;
    let decision = record(&replay, "permission_resolved")?;
    assert_eq!(request["card"]["title"], PERMISSION);
    assert_eq!(request["card"]["origin"], "Worker \u{b7} helper");
    assert_eq!(request["card"]["decision_id"], decision["decision_id"]);
    assert_eq!(decision["decision"], "approve");
    record(&replay, "prompt_finished")?;
    Ok(())
}
