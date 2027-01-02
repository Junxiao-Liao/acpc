use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths,
};
use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed},
    fake_acp_spec::{
        CostSpec, ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Step, finish, text,
    },
};
use anyhow::Context;
use serde_json::{Value, json};

const ROOT: &str = "coordinate the fixture report";
const MIDDLE_TASK: &str = "combine the fixture findings";
const WORKER_TASK: &str = "inspect the fixture";
const WORKER_REPORT: &str = "worker fixture findings";
const MIDDLE_REPORT: &str = "middle fixture synthesis";
const FINAL: &str = "final fixture synthesis";

fn usage(used: u64, size: u64, amount: f64) -> Step {
    Step::Usage {
        used,
        size,
        cost: Some(CostSpec {
            amount,
            currency: "USD".into(),
        }),
    }
}

fn start(prompt: &str, usage_step: Step, label: &str, task: &str) -> PromptScript {
    PromptScript {
        expect_text: Some(prompt.into()),
        ack: None,
        steps: vec![
            usage_step,
            Step::McpCall(McpCallStep {
                tool: "delegate".into(),
                arguments: json!({"tasks":[{"label":label,"task":task}]}),
                record_as: Some("delegate".into()),
                ..McpCallStep::default()
            }),
            finish(),
        ],
    }
}

fn accept_result(usage_step: Step, report: &str) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT UPDATE".into(),
            },
            Step::GoOnWhenEveryAgentReported,
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/".into(),
                save_as: "join".into(),
            }),
            Step::Record {
                kind: "join".into(),
                data: json!({"payload":"{{var:join}}"}),
            },
            usage_step,
            text(report),
            finish(),
        ],
    }
}

fn assert_single_join(rows: &[Value], handle: &str, report: &str) -> anyhow::Result<()> {
    let prompts: Vec<_> = rows.iter().filter(|row| row["kind"] == "prompt").collect();
    assert_eq!(prompts.len(), 2);
    let mut joins = rows.iter().filter(|row| row["kind"] == "join");
    let join = &joins.next().context("missing automatic join")?["payload"];
    assert!(joins.next().is_none());
    assert_eq!(join["complete"], true, "{join}");
    assert_eq!(join["reviews"], json!([]));
    assert_eq!(join["still_running"], json!([]));
    let outcomes = join["outcomes"].as_array().context("missing outcomes")?;
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0]["handle"], handle);
    assert_eq!(outcomes[0]["status"], "done");
    assert_eq!(outcomes[0]["report"], report);
    Ok(())
}

fn assert_usage(
    rows: &[Value],
    scope: &str,
    parent: &str,
    tier: &str,
    expected: (u64, u64, f64),
) -> anyhow::Result<()> {
    let last = &rows
        .iter()
        .rev()
        .find(|row| {
            row["kind"] == "orchestration_update"
                && row["session_id"] == scope
                && row["update"]["sessionUpdate"] == "usage_update"
        })
        .with_context(|| format!("missing {tier} usage"))?["update"];
    assert_eq!(last["parent_session_id"], parent);
    assert_eq!(last["tier"], tier);
    assert_eq!(last["used"], expected.0);
    assert_eq!(last["size"], expected.1);
    assert_eq!(last["cost"], json!({"amount":expected.2,"currency":"USD"}));
    assert_eq!(last["partial_cost"], false);
    Ok(())
}

fn running_tiers<'a>(rows: &'a [Value], root: &str) -> anyhow::Result<(&'a str, &'a str)> {
    let running: Vec<_> = rows
        .iter()
        .filter(|row| {
            row["kind"] == "orchestration_update"
                && row["update"]["sessionUpdate"] == "subagent_update"
                && row["update"]["state"]["state"] == "running"
        })
        .collect();
    assert_eq!(running.len(), 2, "{running:?}");
    let middle_id = running[0]["update"]["sessionId"]
        .as_str()
        .context("missing middle ID")?;
    let worker_id = running[1]["update"]["sessionId"]
        .as_str()
        .context("missing worker ID")?;
    assert_ne!(middle_id, root);
    assert_ne!(worker_id, root);
    assert_ne!(worker_id, middle_id);
    for (row, parent, tier, label) in [
        (running[0], root, "middle", "coordinator"),
        (running[1], middle_id, "worker", "leaf"),
    ] {
        assert_eq!(row["session_id"], parent);
        assert_eq!(row["update"]["parent_session_id"], parent);
        assert_eq!(row["update"]["tier"], tier);
        assert_eq!(row["update"]["title"], label);
    }
    Ok((middle_id, worker_id))
}

fn assert_lead_cost_grows_before_reap(rows: &[Value], root: &str) {
    let root_updates: Vec<_> = rows
        .iter()
        .filter(|row| {
            row["kind"] == "orchestration_update"
                && row["session_id"] == root
                && row["update"]["sessionUpdate"] == "usage_update"
        })
        .map(|row| &row["update"])
        .collect();
    assert!(
        root_updates
            .iter()
            .any(|update| match update["cost"]["amount"].as_f64() {
                Some(amount) => {
                    amount > 8.0 && amount < 16.0 && update["partial_cost"] == false
                }
                None => false,
            }),
        "{root_updates:?}"
    );
}

#[tokio::test]
async fn empty_middle_turn_joins_its_worker_and_rolls_up_cost_through_reap() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![
        start(ROOT, usage(80, 800, 8.0), "coordinator", MIDDLE_TASK),
        accept_result(usage(90, 800, 9.0), FINAL),
    ];
    let (mut middle, middle_log, middle_records) =
        orchestration_scenario(&world, "middle", FakeVersion::V2, true);
    middle.prompts = vec![
        start(MIDDLE_TASK, usage(25, 250, 2.0), "leaf", WORKER_TASK),
        accept_result(usage(40, 250, 4.0), MIDDLE_REPORT),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![PromptScript {
        expect_text: Some(WORKER_TASK.into()),
        ack: None,
        steps: vec![usage(30, 300, 3.0), text(WORKER_REPORT), finish()],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            ROOT,
            &[
                "--middle",
                "middle",
                "--worker",
                "worker",
                "--allow-automated-workers",
            ],
        )
        .await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    let root = completed.session_id().context("missing logical ID")?;
    let rows = world.replay_events(&root, None).await;
    let (middle_id, worker_id) = running_tiers(&rows, &root)?;
    assert_single_join(&read_jsonl(&middle_records), worker_id, WORKER_REPORT)?;
    assert_single_join(&read_jsonl(&lead_records), middle_id, MIDDLE_REPORT)?;
    assert_eq!(
        read_jsonl(&worker_records)
            .iter()
            .filter(|row| row["kind"] == "prompt")
            .count(),
        1
    );
    assert_usage(&rows, worker_id, middle_id, "worker", (30, 300, 3.0))?;
    assert_usage(&rows, middle_id, &root, "middle", (40, 250, 7.0))?;
    assert_usage(&rows, &root, &root, "lead", (90, 800, 16.0))?;
    assert_lead_cost_grows_before_reap(&rows, &root);
    for (role, id) in [("middle", middle_id), ("worker", worker_id)] {
        assert_eq!(
            rows.iter()
                .filter(|row| row["kind"] == "orchestration_update"
                    && row["update"]["sessionUpdate"] == "subagent_update"
                    && row["update"]["sessionId"] == id
                    && row["update"]["state"]["stopReason"] == "completed")
                .count(),
            1
        );
        assert!(harness_is_closed(&role_paths(&world, role).2));
    }
    assert_eq!(
        rows.iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    Ok(())
}
