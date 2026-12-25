use std::path::Path;
use std::time::Duration;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpCallStep, PermissionStep, PromptScript, Step, VarExtraction,
    finish, text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, offer_native_auto_mode, orchestration_scenario, read_jsonl, role_paths,
};
use acpc_e2e::process::CliSession;
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, ROOT, candidate, delegate, join_and_finish, limit, save_candidates, save_limits, script,
};

const MIDDLE_TASK: &str = "split the work";

fn asks_then_answers(id: &str) -> PromptScript {
    script(vec![
        Step::Record {
            kind: "started".into(),
            data: json!({"task":"{{task}}"}),
        },
        Step::Permission(PermissionStep {
            id: id.into(),
            title: "Run fixture command".into(),
            command: Some("echo fixture".into()),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some("once".into()),
            ..PermissionStep::default()
        }),
        text("answered"),
        Step::Record {
            kind: "done".into(),
            data: json!({"task":"{{task}}"}),
        },
        finish(),
    ])
}

fn allow_the_pending_review() -> Vec<Step> {
    vec![
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/reviews/0/ticket".into(),
            save_as: "ticket".into(),
        }),
        Step::McpCall(McpCallStep {
            tool: "resolve_subagent_review".into(),
            arguments: json!({
                "ticket":"{{var:ticket}}",
                "response":{"decision":"allow_once"},
            }),
            ..McpCallStep::default()
        }),
    ]
}

async fn auto_mode_session(world: &AcpcWorld) -> anyhow::Result<CliSession> {
    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "auto".to_owned();
    store.save_settings(&settings).await?;
    drop(store);
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "lead"]);
    let mut session = CliSession::spawn_command(command)?;
    session.wait_session_id(10).await?;
    session.send_line(ROOT).await?;
    Ok(session)
}

async fn run_in_auto_mode(world: &AcpcWorld) -> anyhow::Result<()> {
    let session = auto_mode_session(world).await?;
    session.wait_stdout(FINAL, 1, 20).await?;
    let completed = session.wait_exit(10).await?;
    assert!(completed.success(), "{}", completed.stderr);
    Ok(())
}

#[tokio::test]
async fn one_slot_shared_by_two_tiers_still_finishes_a_pending_review() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    offer_native_auto_mode(&mut lead);
    lead.prompts = vec![
        script(vec![
            delegate(json!({"label":"middle","task":MIDDLE_TASK}), "delegated"),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut agent, agent_log, agent_records) =
        orchestration_scenario(&world, "agent", FakeVersion::V1, true);
    offer_native_auto_mode(&mut agent);
    let mut review = allow_the_pending_review();
    review.push(finish());
    agent.prompts_by_task = [
        (
            MIDDLE_TASK.to_owned(),
            vec![
                script(vec![
                    delegate(json!({"label":"alpha","task":"alpha task"}), "delegated"),
                    finish(),
                ]),
                script(review),
                script(vec![text("the work is done"), finish()]),
            ],
        ),
        ("alpha task".to_owned(), vec![asks_then_answers("alpha")]),
    ]
    .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("agent", &agent, false);
    let agents = || vec![candidate("agent", None, 5)];
    save_candidates(&world, agents(), agents()).await?;
    save_limits(&world, vec![limit("agent", None, 1)]).await?;
    run_in_auto_mode(&world).await?;
    assert_logs_clean(&[lead_log, agent_log]);
    let done = read_jsonl(&agent_records)
        .iter()
        .filter(|row| row["kind"] == "done")
        .count();
    assert_eq!(done, 1);
    Ok(())
}

#[tokio::test]
async fn an_agent_waiting_for_a_review_lets_the_next_one_run() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let beta_done = world.path("beta-done").display().to_string();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    offer_native_auto_mode(&mut lead);
    let mut review = vec![Step::WaitFile {
        path: beta_done.clone(),
        timeout_ms: Some(10_000),
    }];
    review.extend(allow_the_pending_review());
    review.extend([Step::Delay { ms: 1_000 }, finish()]);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[
                    {"label":"alpha","task":"alpha task"},
                    {"label":"beta","task":"beta task"},
                ]}),
                "delegated",
            ),
            finish(),
        ]),
        script(review),
        join_and_finish(),
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    offer_native_auto_mode(&mut worker);
    worker.prompts_by_task = [
        ("alpha task".to_owned(), vec![asks_then_answers("alpha")]),
        (
            "beta task".to_owned(),
            vec![script(vec![
                Step::Record {
                    kind: "started".into(),
                    data: json!({"task":"{{task}}"}),
                },
                text("answered"),
                Step::Record {
                    kind: "done".into(),
                    data: json!({"task":"{{task}}"}),
                },
                Step::WriteFile {
                    path: beta_done,
                    content: "done".into(),
                },
                finish(),
            ])],
        ),
    ]
    .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    run_in_auto_mode(&world).await?;
    assert_logs_clean(&[lead_log, worker_log]);
    let order: Vec<(String, String)> = read_jsonl(&worker_records)
        .iter()
        .filter(|row| matches!(row["kind"].as_str(), Some("started" | "done")))
        .map(|row| {
            (
                row["kind"].as_str().unwrap_or_default().to_owned(),
                row["task"].as_str().unwrap_or_default().to_owned(),
            )
        })
        .collect();
    let expected = [
        ("started", "alpha task"),
        ("started", "beta task"),
        ("done", "beta task"),
        ("done", "alpha task"),
    ]
    .map(|(kind, task)| (kind.to_owned(), task.to_owned()));
    assert_eq!(order, expected);
    Ok(())
}

fn allow_and_record() -> PromptScript {
    script(vec![
        Step::AllowReviews,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes".into(),
            save_as: "outcomes".into(),
        }),
        Step::Record {
            kind: "join".into(),
            data: json!({"outcomes":"{{var:outcomes}}"}),
        },
        text("answered"),
        finish(),
    ])
}

fn reported_outcomes(records: &Path) -> Vec<(String, String)> {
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

async fn wait_for_outcomes(records: &Path, count: usize) -> anyhow::Result<Vec<(String, String)>> {
    for _ in 0..400 {
        let outcomes = reported_outcomes(records);
        if outcomes.len() >= count {
            return Ok(outcomes);
        }
        tokio::time::sleep(Duration::from_millis(75)).await;
    }
    anyhow::bail!(
        "only {:?} of {count} agents reported",
        reported_outcomes(records)
    )
}

fn labelled_tasks(labels: &[&str]) -> Value {
    let tasks: Vec<Value> = labels
        .iter()
        .map(|label| json!({"label":label,"task":format!("{label} task")}))
        .collect();
    json!({ "tasks": tasks })
}

#[tokio::test]
async fn many_agents_that_share_one_slot_and_ask_for_reviews_all_finish() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let middles = ["one", "two", "three"];
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    offer_native_auto_mode(&mut lead);
    lead.repeat_last_prompt = true;
    lead.prompts = vec![
        script(vec![delegate(labelled_tasks(&middles), "all"), finish()]),
        allow_and_record(),
    ];
    let (mut agent, agent_log, _) = orchestration_scenario(&world, "agent", FakeVersion::V1, true);
    offer_native_auto_mode(&mut agent);
    agent.repeat_last_prompt = true;
    for middle in middles {
        let workers = ["left", "right"].map(|side| format!("{middle} {side}"));
        for worker in &workers {
            agent
                .prompts_by_task
                .insert(format!("{worker} task"), vec![asks_then_answers(worker)]);
        }
        let labels: Vec<&str> = workers.iter().map(String::as_str).collect();
        agent.prompts_by_task.insert(
            format!("{middle} task"),
            vec![
                script(vec![delegate(labelled_tasks(&labels), "part"), finish()]),
                allow_and_record(),
            ],
        );
    }
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("agent", &agent, false);
    let agents = || vec![candidate("agent", None, 5)];
    save_candidates(&world, agents(), agents()).await?;
    save_limits(&world, vec![limit("agent", None, 1)]).await?;
    let session = auto_mode_session(&world).await?;
    let outcomes = wait_for_outcomes(&lead_records, middles.len()).await?;
    assert!(
        outcomes.iter().all(|(_, status)| status == "done"),
        "{outcomes:?}"
    );
    assert!(session.wait_exit(10).await?.success());
    let of_workers = reported_outcomes(&role_paths(&world, "agent").1);
    assert_eq!(of_workers.len(), 6, "{of_workers:?}");
    assert!(
        of_workers.iter().all(|(_, status)| status == "done"),
        "{of_workers:?}"
    );
    assert_logs_clean(&[lead_log, agent_log]);
    Ok(())
}

#[tokio::test]
async fn an_agent_cancelled_while_it_waits_to_go_on_keeps_no_slot() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let started = world.path("beta-started").display().to_string();
    let gate = world.path("gate").display().to_string();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    offer_native_auto_mode(&mut lead);
    lead.repeat_last_prompt = true;
    lead.prompts = vec![
        script(vec![
            Step::McpCall(McpCallStep {
                tool: "delegate".into(),
                arguments: labelled_tasks(&["alpha", "beta", "gamma"]),
                extract: vec![VarExtraction {
                    pointer: "/delegated/0/handle".into(),
                    save_as: "alpha".into(),
                }],
                ..McpCallStep::default()
            }),
            finish(),
        ]),
        script(vec![
            Step::WaitFile {
                path: started.clone(),
                timeout_ms: Some(10_000),
            },
            Step::AllowReviews,
            Step::Delay { ms: 400 },
            Step::McpCall(McpCallStep {
                tool: "cancel_subagent".into(),
                arguments: json!({"handle":"{{var:alpha}}"}),
                ..McpCallStep::default()
            }),
            Step::Delay { ms: 400 },
            Step::WriteFile {
                path: gate.clone(),
                content: "open".into(),
            },
            finish(),
        ]),
        allow_and_record(),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    offer_native_auto_mode(&mut worker);
    let waits = script(vec![
        Step::WriteFile {
            path: started,
            content: "started".into(),
        },
        Step::WaitFile {
            path: gate,
            timeout_ms: Some(10_000),
        },
        text("answered"),
        finish(),
    ]);
    worker.prompts_by_task = [
        ("alpha task".to_owned(), vec![asks_then_answers("alpha")]),
        ("beta task".to_owned(), vec![waits]),
        (
            "gamma task".to_owned(),
            vec![script(vec![text("answered"), finish()])],
        ),
    ]
    .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    let session = auto_mode_session(&world).await?;
    let outcomes = wait_for_outcomes(&lead_records, 3).await?;
    let expected = [("alpha", "cancelled"), ("beta", "done"), ("gamma", "done")]
        .map(|(label, status)| (label.to_owned(), status.to_owned()));
    assert_eq!(outcomes, expected);
    assert!(session.wait_exit(10).await?.success());
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}

fn meet(world: &AcpcWorld, own: &str, other: &str) -> PromptScript {
    script(vec![
        Step::WriteFile {
            path: world.path(own).display().to_string(),
            content: "here".into(),
        },
        Step::WaitFile {
            path: world.path(other).display().to_string(),
            timeout_ms: Some(10_000),
        },
        text("answered"),
        finish(),
    ])
}

#[tokio::test]
async fn a_crashed_middle_agent_gives_back_all_slots_of_its_workers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let started = world.path("alpha-started").display().to_string();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    offer_native_auto_mode(&mut lead);
    lead.repeat_last_prompt = true;
    lead.prompts = vec![
        script(vec![
            delegate(labelled_tasks(&["crash"]), "first"),
            finish(),
        ]),
        script(vec![
            delegate(labelled_tasks(&["left", "right"]), "second"),
            finish(),
        ]),
        allow_and_record(),
    ];
    let (mut agent, agent_log, _) = orchestration_scenario(&world, "agent", FakeVersion::V1, true);
    offer_native_auto_mode(&mut agent);
    agent.prompts_by_task = [
        (
            "crash task".to_owned(),
            vec![script(vec![
                delegate(labelled_tasks(&["alpha", "beta"]), "part"),
                Step::WaitFile {
                    path: started.clone(),
                    timeout_ms: Some(10_000),
                },
                Step::Exit { code: 7 },
            ])],
        ),
        (
            "alpha task".to_owned(),
            vec![script(vec![
                Step::WriteFile {
                    path: started,
                    content: "started".into(),
                },
                Step::WaitCancel,
                finish(),
            ])],
        ),
        (
            "left task".to_owned(),
            vec![meet(&world, "left-here", "right-here")],
        ),
        (
            "right task".to_owned(),
            vec![meet(&world, "right-here", "left-here")],
        ),
    ]
    .into();
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("agent", &agent, false);
    let agents = || vec![candidate("agent", None, 5)];
    save_candidates(&world, agents(), agents()).await?;
    save_limits(&world, vec![limit("agent", None, 2)]).await?;
    let session = auto_mode_session(&world).await?;
    let outcomes = wait_for_outcomes(&lead_records, 2).await?;
    let expected = ["left", "right"].map(|label| (label.to_owned(), "done".to_owned()));
    assert_eq!(outcomes, expected);
    assert!(session.wait_exit(10).await?.success());
    assert_logs_clean(&[lead_log, agent_log]);
    Ok(())
}
