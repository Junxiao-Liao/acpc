use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Step, finish, text};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, wait_until_agent_is,
};
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, candidate, delegate, join_and_finish, limit, row, run_lead, save_candidates,
    save_limits, script,
};

fn answer_after(delay_ms: u64, reported: String) -> PromptScript {
    script(vec![
        Step::Delay { ms: delay_ms },
        text("answered"),
        Step::WriteFile {
            path: reported,
            content: "reported".into(),
        },
        finish(),
    ])
}

fn reported_file(world: &AcpcWorld, label: &str) -> String {
    world
        .path(&format!("{label}-reported"))
        .display()
        .to_string()
}

async fn finished_work(
    world: &AcpcWorld,
    lead_records: &std::path::Path,
) -> anyhow::Result<Vec<Value>> {
    let completed = run_lead(world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    let rows = read_jsonl(lead_records);
    let outcomes = row(&rows, "join")["outcomes"]
        .as_array()
        .expect("outcomes")
        .clone();
    for outcome in &outcomes {
        assert_eq!(outcome["status"], "done", "{outcome}");
    }
    Ok(outcomes)
}

fn lead_waits_for_all(world: &AcpcWorld, tasks: &Value) -> Vec<PromptScript> {
    let labels = tasks.as_array().into_iter().flatten();
    let reports = labels.map(|task| Step::WaitFile {
        path: reported_file(world, task["label"].as_str().unwrap_or_default()),
        timeout_ms: Some(20_000),
    });
    let steps = std::iter::once(delegate(json!({ "tasks": tasks }), "delegated"))
        .chain(reports)
        .chain([finish()])
        .collect();
    vec![script(steps), join_and_finish()]
}

#[tokio::test]
async fn waiting_in_the_queue_does_not_use_up_the_time_limit() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = lead_waits_for_all(
        &world,
        &json!([
            {"label":"alpha","task":"alpha task"},
            {"label":"beta","task":"beta task","timeout_secs":8},
        ]),
    );
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task = [
        (
            "alpha task".to_owned(),
            vec![answer_after(8_600, reported_file(&world, "alpha"))],
        ),
        (
            "beta task".to_owned(),
            vec![answer_after(0, reported_file(&world, "beta"))],
        ),
    ]
    .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    let outcomes = finished_work(&world, &lead_records).await?;
    assert_logs_clean(&[lead_log, worker_log]);
    let beta = outcomes
        .iter()
        .find(|outcome| outcome["label"] == "beta")
        .expect("beta outcome");
    assert!(
        beta["elapsed_ms"].as_u64().unwrap_or(u64::MAX) < 8_000,
        "{beta}"
    );
    Ok(())
}

#[tokio::test]
async fn a_middle_agent_is_not_timed_while_all_its_workers_are_queued() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = lead_waits_for_all(
        &world,
        &json!([
            {"label":"first","task":"first part"},
            {"label":"second","task":"second part","timeout_secs":8},
        ]),
    );
    let (mut middle, middle_log, _) =
        orchestration_scenario(&world, "middle", FakeVersion::V1, true);
    let slow_started = wait_until_agent_is(&world, "worker", "state.state", "running");
    let part = |label: &str, task: &str, before: Vec<Step>| {
        vec![
            script(
                before
                    .into_iter()
                    .chain([
                        delegate(
                            json!({"tasks":[{"label":"worker","task":task}]}),
                            "delegated",
                        ),
                        finish(),
                    ])
                    .collect(),
            ),
            answer_after(0, reported_file(&world, label)),
        ]
    };
    middle.prompts_by_task = [
        (
            "first part".to_owned(),
            part("first", "slow task", Vec::new()),
        ),
        (
            "second part".to_owned(),
            part("second", "quick task", vec![slow_started]),
        ),
    ]
    .into();
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task = [
        (
            "slow task".to_owned(),
            vec![answer_after(8_600, reported_file(&world, "slow"))],
        ),
        (
            "quick task".to_owned(),
            vec![answer_after(0, reported_file(&world, "quick"))],
        ),
    ]
    .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(
        &world,
        vec![candidate("middle", None, 5)],
        vec![candidate("worker", None, 5)],
    )
    .await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    let outcomes = finished_work(&world, &lead_records).await?;
    assert_eq!(outcomes.len(), 2);
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    Ok(())
}
