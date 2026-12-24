use std::path::Path;

use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, read_jsonl,
    role_paths,
};
use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed},
    fake_acp_spec::{
        FakeVersion, McpCallStep, PermissionStep, PromptScript, Step, WorkerCommandStep, finish,
        text,
    },
};
use anyhow::Context;
use serde_json::{Value, json};

const ROOT: &str = "try the mutation policy fixture";
const TASK: &str = "review the fixture change";

fn script(prompt: Option<&str>, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: prompt.map(str::to_owned),
        ack: None,
        steps,
    }
}

fn edit(id: &str, path: &Path, allowed: bool, reason: Option<&str>) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        title: id.into(),
        subject: Some(
            json!({"type":"tool_call","toolCall":{"toolCallId":id,"title":id,"kind":"edit","rawInput":{"path":path}}}),
        ),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(if allowed { "once" } else { "deny" }.into()),
        expect_reason_contains: reason.map(str::to_owned),
        ..PermissionStep::default()
    })
}

fn mutation_lead_prompts(path: &Path, coordinator: bool, allow_write: bool) -> Vec<PromptScript> {
    let lead_reason = if coordinator {
        Some("Coordinator tier: delegate workspace edits")
    } else if !allow_write {
        Some("workspace edits are disabled")
    } else {
        None
    };
    vec![
        script(
            Some(ROOT),
            vec![
                edit("lead edit", path, !coordinator && allow_write, lead_reason),
                Step::Permission(PermissionStep {
                    id: "delegate-helper".into(),
                    title: "Use the delegation helper".into(),
                    command: Some(format!(
                        "acpc-worker delegate --task '{TASK}' --label helper"
                    )),
                    expect_outcome: Some("selected".into()),
                    expect_option_id: Some("once".into()),
                    ..PermissionStep::default()
                }),
                Step::WorkerCommand(WorkerCommandStep {
                    args: vec![
                        "delegate".into(),
                        "--task".into(),
                        TASK.into(),
                        "--label".into(),
                        "helper".into(),
                    ],
                    ..WorkerCommandStep::default()
                }),
                finish(),
            ],
        ),
        script(
            None,
            vec![
                Step::ExpectPromptContains {
                    text: "worker approved fixture decision".into(),
                },
                text("lead completed fixture decision"),
                finish(),
            ],
        ),
    ]
}

fn assert_permission_decisions(replay: &[Value], expected: &[(&str, &str)]) {
    let opened: Vec<_> = replay
        .iter()
        .filter(|row| row["kind"] == "permission_requested")
        .collect();
    let decided: Vec<_> = replay
        .iter()
        .filter(|row| row["kind"] == "permission_resolved")
        .collect();
    assert_eq!(opened.len(), expected.len(), "{replay:?}");
    assert_eq!(decided.len(), expected.len(), "{replay:?}");
    for ((request, decision), (title, outcome)) in opened
        .into_iter()
        .zip(decided)
        .zip(expected.iter().copied())
    {
        assert_eq!(request["card"]["title"], title);
        assert_eq!(request["card"]["decision_id"], decision["decision_id"]);
        assert_eq!(decision["decision"], outcome);
    }
}

fn expected_decisions(coordinator: bool, allow_write: bool) -> Vec<(&'static str, &'static str)> {
    if coordinator {
        vec![("worker edit", "approve")]
    } else if allow_write {
        vec![("lead edit", "approve"), ("worker edit", "approve")]
    } else {
        vec![("lead edit", "deny"), ("worker edit", "deny")]
    }
}

async fn verify_mutation_policy(coordinator: bool, allow_write: bool) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let path = world.workspace.join("notes.txt");
    let (mut lead, lead_log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V2, true, false, false);
    lead.expect_delegation_env = None;
    lead.prompts = mutation_lead_prompts(&path, coordinator, allow_write);
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    worker.prompts = vec![script(
        Some(TASK),
        vec![
            edit(
                "worker edit",
                &path,
                allow_write,
                (!allow_write).then_some("workspace edits are disabled"),
            ),
            text("worker approved fixture decision"),
            finish(),
        ],
    )];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let mut args = vec![
        "--worker",
        "worker",
        "--allow-automated-workers",
        "--delegation-policy",
        if coordinator {
            "coordinator"
        } else {
            "flexible"
        },
    ];
    if allow_write {
        args.push("--allow-write");
    }
    let completed = world.prompt_extra("lead", ROOT, &args).await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "lead completed fixture decision");
    assert!(
        !path.exists(),
        "permission fixture must never write the requested file"
    );
    assert_logs_clean(&[lead_log, worker_log]);
    let id = completed.session_id().context("missing logical id")?;
    let replay = world.replay_events(&id, None).await;
    assert_permission_decisions(&replay, &expected_decisions(coordinator, allow_write));
    assert!(harness_is_closed(&role_paths(&world, "worker").2));
    Ok(())
}

#[tokio::test]
async fn coordinator_restriction_overrides_the_workspace_grant_only_for_the_lead()
-> anyhow::Result<()> {
    verify_mutation_policy(true, true).await
}

#[tokio::test]
async fn flexible_lead_and_worker_share_the_headless_write_grant() -> anyhow::Result<()> {
    verify_mutation_policy(false, false).await?;
    verify_mutation_policy(false, true).await
}

fn denied_request_steps(limit: u32) -> Vec<Step> {
    let mut steps = Vec::new();
    for index in 1..=limit {
        steps.push(Step::Permission(PermissionStep {
            id: format!("blocked-{index}"),
            title: format!("blocked request {index}"),
            command: Some(format!("fixture-cli action{index}")),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some("deny".into()),
            expect_reason_contains: Some("not allowlisted by --allow-exec".into()),
            ..PermissionStep::default()
        }));
        steps.push(Step::Record {
            kind: "observed_denial".into(),
            data: json!({"index":index}),
        });
    }
    steps.push(Step::WaitCancel);
    steps
}

#[tokio::test]
async fn worker_denials_trip_the_root_circuit_breaker() -> anyhow::Result<()> {
    const LIMIT: u32 = 20;
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![script(
        Some("exercise worker denial limit"),
        vec![
            Step::McpCall(McpCallStep {
                tool: "delegate".into(),
                arguments: json!({"label":"helper","task":"request blocked fixture command"}),
                ..McpCallStep::default()
            }),
            finish(),
        ],
    )];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    let steps = denied_request_steps(LIMIT);
    worker.prompts = vec![script(Some("request blocked fixture command"), steps)];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "exercise worker denial limit",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(
        !completed.success(),
        "circuit breaker did not stop the root: {completed:?}"
    );
    assert!(completed.stdout.is_empty(), "{completed:?}");
    assert_eq!(
        completed
            .stderr
            .matches("20 permission denials hit the circuit breaker")
            .count(),
        1,
        "{completed:?}"
    );
    let id = completed.session_id().context("missing logical id")?;
    let replay = world.replay_events(&id, None).await;
    let opened: Vec<_> = replay
        .iter()
        .filter(|row| row["kind"] == "permission_requested")
        .collect();
    let decided: Vec<_> = replay
        .iter()
        .filter(|row| row["kind"] == "permission_resolved")
        .collect();
    assert_eq!(opened.len(), LIMIT as usize, "{replay:?}");
    assert_eq!(decided.len(), LIMIT as usize, "{replay:?}");
    for (index, (request, decision)) in opened.into_iter().zip(decided).enumerate() {
        assert_eq!(
            request["card"]["title"],
            format!("blocked request {}", index + 1)
        );
        assert_eq!(request["card"]["origin"], "Worker \u{b7} helper");
        assert_eq!(request["card"]["decision_id"], decision["decision_id"]);
        assert_eq!(decision["decision"], "deny");
    }
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_failed")
            .count(),
        1
    );
    assert!(!replay.iter().any(|row| row["kind"] == "prompt_finished"));
    let records = read_jsonl(&worker_records);
    let observed: Vec<_> = records
        .iter()
        .filter(|row| row["kind"] == "observed_denial")
        .map(|row| row["index"].clone())
        .collect();
    assert!(observed.len() == 19 || observed.len() == 20, "{records:?}");
    assert_eq!(
        observed,
        (1..=observed.len())
            .map(|index| json!(index))
            .collect::<Vec<Value>>()
    );
    assert_logs_clean(&[lead_log, worker_log]);
    assert!(harness_is_closed(&role_paths(&world, "worker").2));
    Ok(())
}
