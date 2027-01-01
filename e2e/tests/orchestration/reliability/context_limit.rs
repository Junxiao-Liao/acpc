use acpc_e2e::acpc_world::{AcpcWorld, Completed, run_capture};
use acpc_e2e::fake_acp_spec::{ExtractPromptStep, FakeVersion, PromptScript, Step, finish, text};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, ROOT, candidate, delegate, join_and_finish, row, save_candidates, script,
};

const STUCK_TASK: &str = "read everything";

fn usage(used: u64) -> Step {
    Step::Usage {
        used,
        size: 100,
        cost: None,
    }
}

fn stuck_at_full_context() -> PromptScript {
    let mut steps = vec![text("read half of the files")];
    for _ in 0..8 {
        steps.extend([usage(100), Step::Delay { ms: 400 }]);
    }
    steps.extend([
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ]);
    script(steps)
}

fn answering(answer: &str) -> PromptScript {
    script(vec![usage(10), text(answer), finish()])
}

async fn run_with_short_stall(world: &AcpcWorld) -> Completed {
    let mut command = world.command();
    command
        .env("ACPC_CONTEXT_STALL_SECS", "2")
        .current_dir(&world.workspace)
        .args(["--harness", "lead", "--prompt", ROOT]);
    run_capture(&mut command, 50).await
}

fn count(rows: &[Value], kind: &str) -> usize {
    rows.iter().filter(|row| row["kind"] == kind).count()
}

#[tokio::test]
async fn nearly_full_worker_is_compacted_before_its_next_prompt() -> anyhow::Result<()> {
    Box::pin(compact_nearly_full_worker(vec![usage(20), finish()])).await
}

#[tokio::test]
async fn compaction_without_a_new_usage_report_counts_as_success() -> anyhow::Result<()> {
    Box::pin(compact_nearly_full_worker(vec![finish()])).await
}

async fn compact_nearly_full_worker(compaction: Vec<Step>) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"group","task":"combine"}]}),
                "delegated",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut middle, middle_log, middle_records) =
        orchestration_scenario(&world, "middle", FakeVersion::V1, true);
    middle.controls.available_commands =
        vec![json!({"name":"compact","description":"Compact the context"})];
    middle.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"helper","task":"inspect"}]}),
                "delegated",
            ),
            usage(90),
            finish(),
        ]),
        PromptScript {
            expect_text: Some("/compact".into()),
            ack: None,
            steps: compaction,
        },
        script(vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT UPDATE".into(),
            },
            text("combined"),
            finish(),
        ]),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![answering("inspected")];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(
        &world,
        vec![candidate("middle", None, 5)],
        vec![candidate("worker", None, 5)],
    )
    .await?;
    let completed = run_with_short_stall(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    let outcome = row(&read_jsonl(&lead_records), "join")["outcomes"][0].clone();
    assert_eq!(outcome["report"], "combined", "{outcome}");
    let rows = read_jsonl(&middle_records);
    assert_eq!(count(&rows, "session_new"), 1);
    assert_eq!(count(&rows, "prompt"), 3);
    Ok(())
}

#[tokio::test]
async fn worker_stuck_at_full_context_continues_in_a_fresh_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"reader","task":STUCK_TASK}]}),
                "delegated",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![answering("read the rest")];
    worker
        .prompts_by_task
        .insert(STUCK_TASK.into(), vec![stuck_at_full_context()]);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let completed = run_with_short_stall(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log, worker_log]);
    let outcome = row(&read_jsonl(&lead_records), "join")["outcomes"][0].clone();
    assert_eq!(outcome["status"], "done", "{outcome}");
    assert_eq!(outcome["report"], "read the rest", "{outcome}");
    let rows = read_jsonl(&worker_records);
    assert_eq!(count(&rows, "session_new"), 2);
    let told = rows
        .iter()
        .filter(|row| row["kind"] == "session_new")
        .nth(1)
        .map_or_default(|row| row["system_text"].to_string());
    assert!(told.contains(STUCK_TASK), "{told}");
    assert!(told.contains("read half of the files"), "{told}");
    Ok(())
}

#[tokio::test]
async fn worker_that_keeps_filling_its_context_fails_and_resumes_by_handoff() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"reader","task":STUCK_TASK}]}),
                "delegated",
            ),
            finish(),
        ]),
        script(vec![
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/outcomes/0".into(),
                save_as: "failed".into(),
            }),
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/outcomes/0/handle".into(),
                save_as: "handle".into(),
            }),
            Step::Record {
                kind: "failed".into(),
                data: json!({"outcome":"{{var:failed}}"}),
            },
            delegate(
                json!({"tasks":[{"resume_handle":"{{var:handle}}"}]}),
                "resumed",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.capabilities.load = true;
    worker.prompts = vec![stuck_at_full_context()];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let completed = run_with_short_stall(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    let failed = &row(&rows, "failed")["outcome"];
    assert_eq!(failed["status"], "failed", "{failed}");
    assert_eq!(failed["failure_kind"], "context_full", "{failed}");
    assert_eq!(failed["resumable"], true, "{failed}");
    assert!(
        failed["report"]
            .as_str()
            .is_some_and(|report| report.contains("the context of the agent is full")),
        "{failed}"
    );
    let rows = read_jsonl(&worker_records);
    assert_eq!(count(&rows, "session_new"), 6);
    assert_eq!(count(&rows, "session_attach"), 0);
    Ok(())
}
