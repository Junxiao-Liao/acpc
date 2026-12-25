use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Step, finish, text};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, candidate, delegate, join_and_finish, limit, row, run_lead, save_candidates,
    save_limits, script,
};

fn slow_answer() -> PromptScript {
    script(vec![Step::Delay { ms: 4_600 }, text("answered"), finish()])
}

fn quick_answer() -> PromptScript {
    script(vec![text("answered"), finish()])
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

fn lead_waits_for_all(tasks: &Value) -> Vec<PromptScript> {
    vec![
        script(vec![
            delegate(json!({ "tasks": tasks }), "delegated"),
            Step::Delay { ms: 7_000 },
            finish(),
        ]),
        join_and_finish(),
    ]
}

#[tokio::test]
async fn waiting_in_the_queue_does_not_use_up_the_time_limit() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = lead_waits_for_all(&json!([
        {"label":"alpha","task":"alpha task"},
        {"label":"beta","task":"beta task","timeout_secs":4},
    ]));
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task = [
        ("alpha task".to_owned(), vec![slow_answer()]),
        ("beta task".to_owned(), vec![quick_answer()]),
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
        beta["elapsed_ms"].as_u64().unwrap_or(u64::MAX) < 4_000,
        "{beta}"
    );
    Ok(())
}

#[tokio::test]
async fn a_middle_agent_is_not_timed_while_all_its_workers_are_queued() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = lead_waits_for_all(&json!([
        {"label":"first","task":"first part"},
        {"label":"second","task":"second part","timeout_secs":4},
    ]));
    let (mut middle, middle_log, _) =
        orchestration_scenario(&world, "middle", FakeVersion::V1, true);
    let part = |task: &str, delay_ms: u64| {
        vec![
            script(vec![
                Step::Delay { ms: delay_ms },
                delegate(json!({"label":"worker","task":task}), "delegated"),
                finish(),
            ]),
            quick_answer(),
        ]
    };
    middle.prompts_by_task = [
        ("first part".to_owned(), part("slow task", 0)),
        ("second part".to_owned(), part("quick task", 500)),
    ]
    .into();
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task = [
        ("slow task".to_owned(), vec![slow_answer()]),
        ("quick task".to_owned(), vec![quick_answer()]),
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
