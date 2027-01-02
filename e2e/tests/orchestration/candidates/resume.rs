use std::path::PathBuf;
use std::time::Instant;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    AttachScript, ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, RpcErrorSpec,
    Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths, wait_until_agent_is,
};
use serde_json::{Value, json};

use super::support::{
    FINAL, LARGE, OTHER, SMALL, StartedAssignment, candidate, delegate, join_and_finish, limit,
    offered_workers, refused_delegate, row, run_lead, save_candidates, save_limits, script,
    seed_offered_workers, started, started_assignments,
};

fn fail_until_open(gate: &str) -> PromptScript {
    script(vec![
        text("half done"),
        Step::RefuseIfFileMissing {
            path: gate.to_owned(),
            error: RpcErrorSpec {
                code: -32603,
                message: "the answer was cut off".into(),
                data: None,
            },
        },
        text("all done"),
        finish(),
    ])
}

async fn failed_then_resumed(
    named_for_resume: Option<&str>,
) -> anyhow::Result<(StartedAssignment, Value)> {
    let world = AcpcWorld::new();
    let gate = world.path("gate").display().to_string();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let mut resume = json!({"resume_handle":"{{var:handle}}"});
    if let Some(name) = named_for_resume {
        resume["candidate"] = json!(name);
    }
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"helper","task":"hard work","candidate":LARGE}]}),
                "first",
            ),
            finish(),
        ]),
        script(vec![
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/outcomes/0/handle".into(),
                save_as: "handle".into(),
            }),
            Step::WriteFile {
                path: gate.clone(),
                content: "open".into(),
            },
            delegate(json!({"tasks":[resume]}), "resumed"),
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    seed_offered_workers(&world, &fail_until_open(&gate));
    save_candidates(&world, Vec::new(), offered_workers()).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log]);
    let mut assignments = started_assignments(&world).await?;
    assert_eq!(assignments.len(), 1, "{assignments:?}");
    let outcome = row(&read_jsonl(&lead_records), "join")["outcomes"][0].clone();
    assert_eq!(outcome["status"], "done", "{outcome}");
    Ok((assignments.remove(0), outcome))
}

#[tokio::test]
async fn a_failed_worker_resumes_on_its_original_candidate() -> anyhow::Result<()> {
    let (assignment, outcome) = Box::pin(failed_then_resumed(None)).await?;
    assert_eq!(assignment, started("helper", "worker", Some("large"), 2));
    assert_eq!(outcome["candidate"], LARGE);
    Ok(())
}

#[tokio::test]
async fn a_failed_worker_can_be_resumed_on_another_candidate() -> anyhow::Result<()> {
    let (assignment, outcome) = Box::pin(failed_then_resumed(Some(SMALL))).await?;
    assert_eq!(assignment, started("helper", "worker", Some("small"), 2));
    assert_eq!(outcome["candidate"], SMALL);
    Ok(())
}

fn middle_that_crashes_after_its_workers_reported(world: &AcpcWorld, done: &str) -> Scenario {
    let (mut middle, _, _) = orchestration_scenario(world, "middle", FakeVersion::V1, true);
    middle.prompts_by_task = [(
        "split the work".to_owned(),
        vec![script(vec![
            delegate(
                json!({"tasks":[
                    {"label":"first","task":"slow work","candidate":LARGE},
                    {"label":"helper","task":"hard work","candidate":LARGE},
                ]}),
                "delegated",
            ),
            Step::WaitFile {
                path: format!("{done}-hard work"),
                timeout_ms: Some(10_000),
            },
            wait_until_agent_is(world, "helper", "state.state", "idle"),
            Step::Exit { code: 9 },
        ])],
    )]
    .into();
    middle.prompts = vec![script(vec![text("back"), finish()]), join_and_finish()];
    middle
}

#[tokio::test]
async fn a_resumed_middle_agent_learns_who_did_the_work_and_how_long_it_took() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let done = world.path("done").display().to_string();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"middle","task":"split the work"}]}),
                "first",
            ),
            finish(),
        ]),
        script(vec![
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/outcomes/0/handle".into(),
                save_as: "handle".into(),
            }),
            delegate(
                json!({"tasks":[{"task":"go on","resume_handle":"{{var:handle}}"}]}),
                "resumed",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let middle = middle_that_crashes_after_its_workers_reported(&world, &done);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    seed_offered_workers(
        &world,
        &script(vec![
            Step::Delay { ms: 3_000 },
            text("the work is done"),
            Step::WriteFile {
                path: format!("{done}-{{{{task}}}}"),
                content: "done".into(),
            },
            finish(),
        ]),
    );
    save_candidates(
        &world,
        vec![candidate("middle", None, 5)],
        offered_workers(),
    )
    .await?;
    save_limits(&world, vec![limit("worker", None, 1)]).await?;
    let started = Instant::now();
    let completed = run_lead(&world).await;
    let whole_time = started.elapsed().as_millis();
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log]);
    let rows = read_jsonl(&role_paths(&world, "middle").1);
    let outcomes = row(&rows, "join")["outcomes"]
        .as_array()
        .expect("outcomes")
        .clone();
    let working_time = |label: &str| {
        let outcome = outcomes
            .iter()
            .find(|outcome| outcome["label"] == label)
            .expect("outcome");
        assert_eq!(outcome["candidate"], LARGE, "{outcome}");
        outcome["elapsed_ms"].as_u64().unwrap_or_default()
    };
    let (first, queued) = (working_time("first"), working_time("helper"));
    assert!(first >= 3_000 && queued >= 3_000, "{outcomes:?}");
    assert!(
        u128::from(first + queued) <= whole_time,
        "the time in the queue counts as working time: {outcomes:?}"
    );
    Ok(())
}

fn resumable_lead(world: &AcpcWorld, prompts: Vec<PromptScript>) -> (PathBuf, PathBuf) {
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(world, "lead", FakeVersion::V1, true);
    lead.capabilities.load = true;
    lead.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    lead.prompts = prompts;
    world.seed_fake_harness_as("lead", &lead, true);
    (lead_log, lead_records)
}

async fn failed_large_worker(world: &AcpcWorld, gate: &str) -> anyhow::Result<(String, String)> {
    let start = delegate(
        json!({"tasks":[{"label":"helper","task":"hard work","candidate":LARGE}]}),
        "first",
    );
    let (_, lead_records) = resumable_lead(
        world,
        vec![script(vec![start, finish()]), join_and_finish()],
    );
    seed_offered_workers(world, &fail_until_open(gate));
    save_candidates(world, Vec::new(), offered_workers()).await?;
    let failed = run_lead(world).await;
    let session = failed.session_id().expect("session");
    let handle = row(&read_jsonl(&lead_records), "join")["outcomes"][0]["handle"]
        .as_str()
        .expect("handle")
        .to_owned();
    std::fs::write(gate, "open")?;
    Ok((session, handle))
}

async fn resume_with(
    world: &AcpcWorld,
    session: &str,
    steps: Vec<Step>,
) -> anyhow::Result<Vec<Value>> {
    let (lead_log, lead_records) = resumable_lead(world, vec![script(steps), join_and_finish()]);
    std::fs::write(&lead_records, "")?;
    let resumed = world
        .run(&["--resume", session, "--prompt", "go on"], 30)
        .await;
    assert!(resumed.success(), "{}", resumed.stderr);
    assert_logs_clean(&[lead_log]);
    Ok(read_jsonl(&lead_records))
}

#[tokio::test]
async fn a_worker_never_silently_resumes_on_a_candidate_that_did_not_run_it() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let gate = world.path("gate").display().to_string();
    let (session, handle) = failed_large_worker(&world, &gate).await?;
    save_candidates(
        &world,
        Vec::new(),
        vec![candidate("worker", None, 5), candidate("other", None, 5)],
    )
    .await?;
    let resume = json!({"resume_handle":handle});
    let resume_on_other = json!({"resume_handle":handle,"candidate":OTHER});
    let rows = resume_with(
        &world,
        &session,
        vec![
            refused_delegate(json!({"tasks":[resume]}), "refused"),
            delegate(json!({"tasks":[resume_on_other]}), "resumed"),
            finish(),
        ],
    )
    .await?;
    let refusal = row(&rows, "refused")["text"].as_str().unwrap_or_default();
    assert!(
        refusal.contains("can no longer be chosen")
            && refusal.contains("- worker (intelligence 5)"),
        "{refusal}"
    );
    assert_eq!(row(&rows, "join")["outcomes"][0]["status"], "done");
    assert_eq!(
        started_assignments(&world).await?,
        [started("helper", "other", None, 2)]
    );
    Ok(())
}

#[tokio::test]
async fn a_worker_stored_without_its_candidate_resumes_where_it_ran() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate").display().to_string();
    let (session, handle) = failed_large_worker(&world, &gate).await?;
    acpc_e2e::db_fixtures::connect(&world.data_dir)
        .await?
        .execute("UPDATE subagent_assignments SET candidate = NULL", ())
        .await?;
    let rows = resume_with(
        &world,
        &session,
        vec![
            delegate(json!({"tasks":[{"resume_handle":handle}]}), "resumed"),
            finish(),
        ],
    )
    .await?;
    let outcome = &row(&rows, "join")["outcomes"][0];
    assert_eq!(outcome["status"], "done", "{outcome}");
    assert_eq!(outcome["candidate"], LARGE, "{outcome}");
    Ok(())
}

#[tokio::test]
async fn cancelling_a_worker_that_ended_long_ago_tells_its_state() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("gate").display().to_string();
    let (session, handle) = failed_large_worker(&world, &gate).await?;
    let (lead_log, lead_records) = resumable_lead(
        &world,
        vec![script(vec![
            Step::McpCall(McpCallStep {
                tool: "cancel_subagent".into(),
                arguments: json!({"handle": handle}),
                record_as: Some("cancelled".into()),
                ..McpCallStep::default()
            }),
            text(FINAL),
            finish(),
        ])],
    );
    let resumed = world
        .run(&["--resume", &session, "--prompt", "stop it"], 30)
        .await;
    assert!(resumed.success(), "{}", resumed.stderr);
    assert_logs_clean(&[lead_log]);
    let rows = read_jsonl(&lead_records);
    let answer = row(&rows, "cancelled")["text"]
        .as_str()
        .expect("answer of the tool");
    assert_eq!(
        serde_json::from_str::<Value>(answer)?,
        json!({"handle": handle, "state": "failed"})
    );
    Ok(())
}
