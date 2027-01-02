use std::path::Path;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, Step, finish, text,
};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use acpc_e2e::waiting::wait_until;
use anyhow::{Context, ensure};
use serde_json::{Value, json};

fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

fn delegate(labels: &[&str]) -> Step {
    let tasks: Vec<Value> = labels
        .iter()
        .map(|label| json!({"label":label,"task":format!("{label} task")}))
        .collect();
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({ "tasks": tasks }),
        record_as: Some("delegated".into()),
        ..McpCallStep::default()
    })
}

fn record_outcomes() -> PromptScript {
    script(vec![
        Step::GoOnWhenEveryAgentReported,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes".into(),
            save_as: "outcomes".into(),
        }),
        Step::Record {
            kind: "join".into(),
            data: json!({"outcomes":"{{var:outcomes}}"}),
        },
        finish(),
    ])
}

fn record_task(kind: &str) -> Step {
    Step::Record {
        kind: kind.into(),
        data: json!({"task":"{{task}}"}),
    }
}

fn worker_that_waits_for(gate: &Path) -> PromptScript {
    script(vec![
        record_task("working"),
        Step::WaitFile {
            path: gate.display().to_string(),
            timeout_ms: None,
        },
        text("answered"),
        record_task("ended"),
        finish(),
    ])
}

async fn save_limit(client: &HostClient, max_concurrent: u32) -> anyhow::Result<()> {
    save_limit_of(client, "worker", max_concurrent).await
}

async fn save_limit_of(
    client: &HostClient,
    harness: &str,
    max_concurrent: u32,
) -> anyhow::Result<()> {
    let limits = json!([
        {"harness_id":harness,"model_id":null,"max_concurrent":max_concurrent}
    ]);
    let saved = client
        .put_json("/api/settings", json!({"concurrency_limits":limits}))
        .await?;
    ensure!(saved.ok(), "{}", saved.raw);
    Ok(())
}

fn recorded_tasks(records: &Path, kind: &str) -> Vec<String> {
    read_jsonl(records)
        .iter()
        .filter(|row| row["kind"] == kind)
        .filter_map(|row| row["task"].as_str().map(str::to_owned))
        .collect()
}

fn working(records: &Path) -> Vec<String> {
    recorded_tasks(records, "working")
}

async fn wait_for_tasks(records: &Path, kind: &str, count: usize) -> anyhow::Result<Vec<String>> {
    wait_until(&format!("{count} {kind} workers"), async || {
        let tasks = recorded_tasks(records, kind);
        ensure!(tasks.len() >= count, "{tasks:?}");
        Ok(tasks)
    })
    .await
}

async fn wait_until_working(records: &Path, count: usize) -> anyhow::Result<Vec<String>> {
    wait_for_tasks(records, "working", count).await
}

async fn wait_for_delegated_states(records: &Path) -> anyhow::Result<Vec<String>> {
    wait_until("the answer to the delegation", async || {
        let rows = read_jsonl(records);
        let delegated = rows
            .iter()
            .find(|row| row["kind"] == "delegated")
            .context("nothing is delegated yet")?;
        let answer: Value = serde_json::from_str(delegated["text"].as_str().unwrap_or_default())?;
        Ok(answer["delegated"]
            .as_array()
            .context("delegated agents")?
            .iter()
            .map(|agent| agent["state"].as_str().unwrap_or_default().to_owned())
            .collect())
    })
    .await
}

fn most_working_at_once(records: &Path) -> i32 {
    read_jsonl(records)
        .iter()
        .scan(0, |now, row| {
            *now += match row["kind"].as_str() {
                Some("working") => 1,
                Some("ended") => -1,
                _ => 0,
            };
            Some(*now)
        })
        .max()
        .unwrap_or_default()
}

fn outcomes(records: &Path) -> Vec<(String, String)> {
    let mut outcomes: Vec<(String, String)> = read_jsonl(records)
        .iter()
        .filter(|row| row["kind"] == "join")
        .flat_map(|row| row["outcomes"].as_array().cloned().unwrap_or_default())
        .map(|outcome| {
            let text = |name: &str| outcome[name].as_str().unwrap_or_default().to_owned();
            (text("label"), text("status"))
        })
        .collect();
    outcomes.sort_unstable();
    outcomes
}

async fn configure(client: &HostClient) -> anyhow::Result<String> {
    save_two_tiers(client, "worker").await?;
    save_limit(client, 1).await?;
    new_session(client).await
}

async fn save_two_tiers(client: &HostClient, worker: &str) -> anyhow::Result<()> {
    let settings = json!({
        "tier_mode": "two_tier",
        "lead_harness": "lead",
        "worker_candidates": [{"harness_id":worker}],
        "allow_automated_workers": true,
    });
    let saved = client.put_json("/api/settings", settings).await?;
    ensure!(saved.ok(), "{}", saved.raw);
    Ok(())
}

async fn new_session(client: &HostClient) -> anyhow::Result<String> {
    let created = client
        .create_session(json!({"harness":"lead","workspace":"project"}))
        .await?;
    ensure!(created.status == 201, "{}", created.raw);
    Ok(created.body["id"]
        .as_str()
        .context("session id")?
        .to_owned())
}

#[tokio::test]
async fn changed_limits_reach_agents_that_are_queued_or_running() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let gate = |task: &str| world.path(&format!("{task} gate"));
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.repeat_last_prompt = true;
    lead.prompts = vec![
        script(vec![
            delegate(&["alpha", "beta", "gamma", "delta"]),
            finish(),
        ]),
        record_outcomes(),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts_by_task = ["alpha", "beta", "gamma", "delta"]
        .map(|label| format!("{label} task"))
        .map(|task| (task.clone(), vec![worker_that_waits_for(&gate(&task))]))
        .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let (host, client, _) = launch_host(&world, true).await?;
    let session = configure(&client).await?;
    let mut stream = client.stream_sse(&session).await?;
    ensure!(client.submit_prompt(&session, "root task").await?.ok());

    assert_eq!(
        wait_until_working(&worker_records, 1).await?,
        ["alpha task"]
    );
    assert_eq!(
        wait_for_delegated_states(&lead_records).await?,
        ["starting", "queued", "queued", "queued"]
    );
    assert_eq!(working(&worker_records).len(), 1);
    save_limit(&client, 3).await?;
    let mut tasks = wait_until_working(&worker_records, 3).await?;
    tasks.sort_unstable();
    assert_eq!(tasks, ["alpha task", "beta task", "gamma task"]);
    save_limit(&client, 1).await?;
    std::fs::write(gate("delta task"), "open")?;
    for (ended, task) in (1..).zip(["alpha task", "beta task"]) {
        std::fs::write(gate(task), "open")?;
        wait_for_tasks(&worker_records, "ended", ended).await?;
        assert_eq!(working(&worker_records).len(), 3);
    }
    std::fs::write(gate("gamma task"), "open")?;
    let ended = stream.wait_for_json("\"kind\":\"prompt_f", 30).await?;
    assert_eq!(ended["kind"], "prompt_finished", "{ended}");
    drop(stream);
    ensure!(host.wait_exit(20).await?.success());
    let expected =
        ["alpha", "beta", "delta", "gamma"].map(|label| (label.to_owned(), "done".to_owned()));
    assert_eq!(outcomes(&lead_records), expected);
    assert_logs_clean(&[lead_log, worker_log]);
    let order: Vec<(String, String)> = read_jsonl(&worker_records)
        .iter()
        .filter(|row| matches!(row["kind"].as_str(), Some("working" | "ended")))
        .map(|row| {
            let text = |name: &str| row[name].as_str().unwrap_or_default().to_owned();
            (text("kind"), text("task"))
        })
        .collect();
    let last_four = [
        ("ended", "beta task"),
        ("ended", "gamma task"),
        ("working", "delta task"),
        ("ended", "delta task"),
    ]
    .map(|(kind, task)| (kind.to_owned(), task.to_owned()));
    assert_eq!(order[4..], last_four, "{order:?}");
    Ok(())
}

#[tokio::test]
async fn a_cancelled_turn_frees_the_slots_of_running_and_queued_agents() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let (mut lead, _, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.repeat_last_prompt = true;
    lead.prompts = vec![script(vec![delegate(&["alpha", "beta"]), finish()])];
    let (mut worker, _, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![
        record_task("working"),
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let (host, client, _) = launch_host(&world, true).await?;
    let session = configure(&client).await?;
    let mut stream = client.stream_sse(&session).await?;
    for round in 1..=3 {
        let submitted = client.submit_prompt(&session, "root task").await?;
        ensure!(submitted.ok(), "{}", submitted.raw);
        let turn = submitted.body["turn_id"].as_str().context("turn id")?;
        assert_eq!(
            wait_until_working(&worker_records, round).await?,
            vec!["alpha task"; round]
        );
        ensure!(client.cancel_turn(&session, turn).await?.ok());
        let ended = stream
            .wait_for_json("\"kind\":\"prompt_cancelled\"", 20)
            .await?;
        assert_eq!(ended["kind"], "prompt_cancelled", "{ended}");
    }
    drop(stream);
    ensure!(host.wait_exit(20).await?.success());
    assert_eq!(working(&worker_records).len(), 3);
    Ok(())
}

#[tokio::test]
async fn a_limit_counts_the_workers_of_one_session_but_not_its_lead() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let gate = world.path("gate");
    let gate_text = gate.display().to_string();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.repeat_last_prompt = true;
    lead.prompts = vec![
        script(vec![
            delegate(&["alpha", "beta"]),
            Step::WaitFile {
                path: gate_text,
                timeout_ms: None,
            },
            finish(),
        ]),
        record_outcomes(),
    ];
    for task in ["alpha task", "beta task"] {
        lead.prompts_by_task
            .insert(task.into(), vec![worker_that_waits_for(&gate)]);
    }
    world.seed_fake_harness_as("lead", &lead, true);
    let (host, client, _) = launch_host(&world, true).await?;
    save_two_tiers(&client, "lead").await?;
    save_limit_of(&client, "lead", 1).await?;
    let mut streams = Vec::new();
    for _ in 0..2 {
        let session = new_session(&client).await?;
        streams.push(client.stream_sse(&session).await?);
        ensure!(client.submit_prompt(&session, "root task").await?.ok());
    }
    assert_eq!(
        wait_until_working(&lead_records, 2).await?,
        ["alpha task", "alpha task"]
    );
    assert_eq!(working(&lead_records).len(), 2);
    std::fs::write(&gate, "open")?;
    for stream in &mut streams {
        let ended = stream.wait_for_json("\"kind\":\"prompt_f", 30).await?;
        assert_eq!(ended["kind"], "prompt_finished", "{ended}");
    }
    drop(streams);
    ensure!(host.wait_exit(20).await?.success());
    let expected =
        ["alpha", "alpha", "beta", "beta"].map(|label| (label.to_owned(), "done".to_owned()));
    assert_eq!(outcomes(&lead_records), expected);
    assert_eq!(
        most_working_at_once(&lead_records),
        2,
        "more than one worker ran in a session"
    );
    assert_logs_clean(&[lead_log]);
    Ok(())
}
