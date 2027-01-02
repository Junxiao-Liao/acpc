use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, finish};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, simple_join_worker,
    wait_until_workers_answered,
};
use serde_json::json;

use super::support::{
    FINAL, LARGE, OFFERED_LIST, candidate, delegate, join_and_finish, model, offered_workers, row,
    run_lead, save_candidates, script, seed_answering_workers, started, started_assignments,
};

#[tokio::test]
async fn each_tier_chooses_only_among_the_agents_directly_below_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate");
    std::fs::write(&gate, "open")?;
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"middle","task":"split the work"}]}),
                "lead",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut middle, middle_log, middle_records) =
        orchestration_scenario(&world, "middle", FakeVersion::V1, true);
    middle.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"alpha","task":"alpha task","candidate":LARGE}]}),
                "middle",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    let worker_logs = seed_answering_workers(&world, &gate);
    save_candidates(
        &world,
        vec![candidate("middle", None, 8)],
        offered_workers(),
    )
    .await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log, middle_log]);
    assert_logs_clean(&worker_logs);
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("alpha", "worker", Some("large"), 1),
            started("middle", "middle", None, 1),
        ]
    );
    let told = |records| {
        row(&read_jsonl(records), "session_new")["system_text"]
            .as_str()
            .unwrap_or_default()
            .to_owned()
    };
    assert!(!told(&lead_records).contains("Several agents"));
    assert!(told(&middle_records).contains(OFFERED_LIST));
    Ok(())
}

#[tokio::test]
async fn a_candidate_model_named_default_is_not_the_default_of_the_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate");
    std::fs::write(&gate, "open")?;
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let mut delegation = vec![delegate(
        json!({"tasks":[
            {"label":"alpha","task":"alpha task","candidate":"worker/default"},
            {"label":"beta","task":"beta task","candidate":"worker"},
        ]}),
        "delegated",
    )];
    delegation.extend(wait_until_workers_answered(
        &gate,
        &["alpha task", "beta task"],
    ));
    delegation.push(finish());
    lead.prompts = vec![script(delegation), join_and_finish()];
    world.seed_fake_harness_as("lead", &lead, true);
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.controls.models = ["default", "small"].map(model).to_vec();
    worker.controls.current_model = "small".into();
    worker.prompts = vec![simple_join_worker(&gate)];
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(
        &world,
        Vec::new(),
        vec![
            candidate("worker", Some("default"), 9),
            candidate("worker", None, 3),
        ],
    )
    .await?;
    acpc_e2e::db_fixtures::open_store(&world.data_dir)
        .await?
        .set_harness_default_model("worker", Some("small"))
        .await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log, worker_log]);
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("alpha", "worker", Some("default"), 1),
            started("beta", "worker", Some("small"), 1),
        ]
    );
    Ok(())
}
