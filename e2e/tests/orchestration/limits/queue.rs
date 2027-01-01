use std::path::Path;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, McpCallStep, Step, VarExtraction, finish};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths, wait_until_workers_reported,
};
use acpc_e2e::process::wait_for_path;
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, LARGE, SMALL, candidate, delegate, join_and_finish, limit, meet, offered_workers,
    refused_delegate, row, run_lead, save_candidates, save_limits, script, seed_answering_workers,
};

fn release(gate: &Path, tasks: &[&str]) -> Vec<Step> {
    let mut steps = vec![Step::WriteFile {
        path: gate.display().to_string(),
        content: "release".into(),
    }];
    steps.extend(wait_until_workers_reported(gate, tasks));
    steps.push(finish());
    steps
}

fn tasks(candidates: &[(&str, &str)]) -> Value {
    let tasks: Vec<Value> = candidates
        .iter()
        .map(|(label, candidate)| {
            json!({"label":label,"task":format!("{label} task"),"candidate":candidate})
        })
        .collect();
    json!({ "tasks": tasks })
}

fn states(delegated: &Value) -> Vec<(String, String)> {
    let output: Value =
        serde_json::from_str(delegated["text"].as_str().unwrap_or_default()).expect("delegated");
    output["delegated"]
        .as_array()
        .expect("descriptors")
        .iter()
        .map(|child| {
            (
                child["handle"].as_str().unwrap_or_default().to_owned(),
                child["state"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect()
}

fn named(expected: &[(&str, &str)]) -> Vec<(String, String)> {
    expected
        .iter()
        .map(|(label, state)| ((*label).to_owned(), (*state).to_owned()))
        .collect()
}

#[tokio::test]
async fn agents_over_a_harness_or_model_limit_wait_for_a_free_slot() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let mut steps = vec![
        delegate(
            tasks(&[
                ("alpha", LARGE),
                ("beta", LARGE),
                ("gamma", SMALL),
                ("delta", SMALL),
            ]),
            "batch",
        ),
        refused_delegate(json!({"tasks":[{"task":"which one?"}]}), "refused"),
    ];
    steps.extend(release(
        &gate,
        &["alpha task", "beta task", "gamma task", "delta task"],
    ));
    lead.prompts = vec![script(steps), join_and_finish()];
    world.seed_fake_harness_as("lead", &lead, true);
    let worker_logs = seed_answering_workers(&world, &gate);
    save_candidates(&world, Vec::new(), offered_workers()).await?;
    save_limits(
        &world,
        vec![limit("worker", None, 2), limit("worker", Some("large"), 1)],
    )
    .await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log]);
    assert_logs_clean(&worker_logs);

    let rows = read_jsonl(&lead_records);
    assert_eq!(
        states(row(&rows, "batch")),
        named(&[
            ("alpha", "starting"),
            ("beta", "queued"),
            ("gamma", "starting"),
            ("delta", "queued"),
        ])
    );
    let batch: Value = serde_json::from_str(row(&rows, "batch")["text"].as_str().unwrap_or(""))?;
    let note = batch["note"].as_str().unwrap_or_default();
    assert!(
        note.contains("(worker/large: at most 1 at once, worker: at most 2 at once)")
            && note.contains("free slot now: other."),
        "{note}"
    );
    let refused = row(&rows, "refused")["text"].as_str().unwrap_or_default();
    assert!(
        refused.contains("- worker/large (intelligence 9, free slots now: 0)")
            && refused.contains("- other (intelligence 5)\n"),
        "{refused}"
    );
    let outcomes = row(&rows, "join")["outcomes"].as_array().expect("outcomes");
    assert_eq!(outcomes.len(), 4);
    assert!(outcomes.iter().all(|outcome| outcome["status"] == "done"));

    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let beta: Vec<&Value> = events
        .iter()
        .map(|event| &event["update"])
        .filter(|update| update["sessionUpdate"] == "subagent_update" && update["title"] == "beta")
        .map(|update| &update["state"])
        .collect();
    assert_eq!(
        beta[0],
        &json!({
            "state":"queued",
            "limit":{"harnessId":"worker","modelId":"large","maxConcurrent":1},
        })
    );
    let shown: Vec<&str> = beta
        .iter()
        .filter_map(|state| state["state"].as_str())
        .collect();
    assert_eq!(shown, ["queued", "running", "idle"]);
    Ok(())
}

#[tokio::test]
async fn a_limit_of_one_runs_agents_strictly_one_after_the_other() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate");
    std::fs::write(&gate, "open")?;
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[
                    {"label":"alpha","task":"alpha task"},
                    {"label":"beta","task":"beta task"},
                    {"label":"gamma","task":"gamma task"},
                ]}),
                "batch",
            ),
            Step::Delay { ms: 2_500 },
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![
        Step::Delay { ms: 100 },
        Step::Text {
            text: "answered".into(),
        },
        Step::Record {
            kind: "done".into(),
            data: json!({"task":"{{task}}"}),
        },
        finish(),
    ])];
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log, worker_log]);
    let order: Vec<String> = read_jsonl(&worker_records)
        .iter()
        .filter_map(|row| row["kind"].as_str())
        .filter(|kind| matches!(*kind, "session_new" | "done"))
        .map(str::to_owned)
        .collect();
    assert_eq!(order, ["session_new", "done"].repeat(3));
    Ok(())
}

#[tokio::test]
async fn a_queued_agent_can_be_cancelled_before_it_starts() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let mut steps = vec![
        Step::McpCall(McpCallStep {
            tool: "delegate".into(),
            arguments: json!({"tasks":[
                {"label":"alpha","task":"alpha task"},
                {"label":"beta","task":"beta task"},
            ]}),
            extract: vec![VarExtraction {
                pointer: "/delegated/1/handle".into(),
                save_as: "beta".into(),
            }],
            record_as: Some("batch".into()),
            ..McpCallStep::default()
        }),
        Step::McpCall(McpCallStep {
            tool: "cancel_subagent".into(),
            arguments: json!({"handle":"{{var:beta}}"}),
            ..McpCallStep::default()
        }),
    ];
    steps.extend(release(&gate, &["alpha task"]));
    lead.prompts = vec![script(steps), join_and_finish()];
    world.seed_fake_harness_as("lead", &lead, true);
    let worker_logs = seed_answering_workers(&world, &gate);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log]);
    assert_logs_clean(&worker_logs);
    let rows = read_jsonl(&lead_records);
    let batch: Value = serde_json::from_str(row(&rows, "batch")["text"].as_str().unwrap_or(""))?;
    let note = batch["note"].as_str().unwrap_or_default();
    assert!(
        note.contains("worker: at most 1 at once") && !note.contains("free slot now"),
        "{note}"
    );
    let mut finished: Vec<(&str, &str)> = row(&rows, "join")["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .map(|outcome| {
            (
                outcome["label"].as_str().unwrap_or_default(),
                outcome["status"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    finished.sort_unstable();
    assert_eq!(finished, [("alpha", "done"), ("beta", "cancelled")]);
    let started = read_jsonl(&role_paths(&world, "worker").1)
        .iter()
        .filter(|row| row["kind"] == "session_new")
        .count();
    assert_eq!(started, 1, "the cancelled agent was started");
    Ok(())
}

#[tokio::test]
async fn a_limit_saved_by_another_process_lets_a_queued_agent_start() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let labels = ["alpha", "beta"].map(|label| (label, "worker"));
    lead.prompts = vec![
        script(vec![
            delegate(tasks(&labels), "delegated"),
            Step::WaitFile {
                path: world.path("both").display().to_string(),
                timeout_ms: Some(20_000),
            },
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task = [
        (
            "alpha task".to_owned(),
            vec![meet(&world, "alpha-here", "beta-here")],
        ),
        (
            "beta task".to_owned(),
            vec![meet(&world, "beta-here", "alpha-here")],
        ),
    ]
    .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;

    let raise_limit = async {
        wait_for_path(&world.path("alpha-here"), 20).await?;
        let raised = world
            .run(&["fusion", "set", "--limit", "harness=worker,max=2"], 15)
            .await;
        assert!(raised.success(), "{}", raised.stderr);
        wait_for_path(&world.path("beta-here"), 10).await?;
        tokio::time::sleep(std::time::Duration::from_secs(1)).await;
        std::fs::write(world.path("both"), "here")?;
        anyhow::Ok(())
    };
    let (completed, raised) = tokio::join!(run_lead(&world), raise_limit);
    raised?;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log, worker_log]);
    let rows = read_jsonl(&lead_records);
    assert_eq!(
        states(row(&rows, "delegated")),
        named(&[("alpha", "starting"), ("beta", "queued")])
    );
    for outcome in row(&rows, "join")["outcomes"].as_array().expect("outcomes") {
        assert_eq!(outcome["status"], "done", "{outcome}");
    }
    Ok(())
}
