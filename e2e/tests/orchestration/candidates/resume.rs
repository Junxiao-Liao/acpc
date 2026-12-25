use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths,
};
use serde_json::{Value, json};

use super::support::{
    FINAL, LARGE, SMALL, StartedAssignment, candidate, delegate, join_and_finish, offered_workers,
    row, run_lead, save_candidates, script, seed_offered_workers, started, started_assignments,
};

fn crash_until_open(gate: &str) -> PromptScript {
    script(vec![
        text("half done"),
        Step::ExitIfFileMissing {
            path: gate.to_owned(),
            code: 9,
        },
        text("all done"),
        finish(),
    ])
}

async fn crashed_then_resumed(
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
                json!({"label":"helper","task":"hard work","candidate":LARGE}),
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
            delegate(resume, "resumed"),
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    seed_offered_workers(&world, &crash_until_open(&gate));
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
async fn a_crashed_worker_resumes_on_its_original_candidate() -> anyhow::Result<()> {
    let (assignment, outcome) = Box::pin(crashed_then_resumed(None)).await?;
    assert_eq!(assignment, started("helper", "worker", Some("large"), 2));
    assert_eq!(outcome["candidate"], LARGE);
    Ok(())
}

#[tokio::test]
async fn a_crashed_worker_can_be_resumed_on_another_candidate() -> anyhow::Result<()> {
    let (assignment, outcome) = Box::pin(crashed_then_resumed(Some(SMALL))).await?;
    assert_eq!(assignment, started("helper", "worker", Some("small"), 2));
    assert_eq!(outcome["candidate"], SMALL);
    Ok(())
}

fn middle_that_crashes_after_its_worker_reported(world: &AcpcWorld, done: &str) -> Scenario {
    let (mut middle, _, _) = orchestration_scenario(world, "middle", FakeVersion::V1, true);
    middle.prompts_by_task = [(
        "split the work".to_owned(),
        vec![script(vec![
            delegate(
                json!({"label":"helper","task":"hard work","candidate":LARGE}),
                "delegated",
            ),
            Step::WaitFile {
                path: done.to_owned(),
                timeout_ms: Some(10_000),
            },
            Step::Delay { ms: 500 },
            Step::Exit { code: 9 },
        ])],
    )]
    .into();
    middle.prompts = vec![script(vec![text("back"), finish()]), join_and_finish()];
    middle
}

#[tokio::test]
async fn a_resumed_middle_agent_learns_which_candidate_did_the_work() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let done = world.path("worker-done").display().to_string();
    let (mut lead, lead_log, _) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(json!({"label":"middle","task":"split the work"}), "first"),
            finish(),
        ]),
        script(vec![
            Step::ExtractPrompt(ExtractPromptStep {
                pointer: "/outcomes/0/handle".into(),
                save_as: "handle".into(),
            }),
            delegate(
                json!({"task":"go on","resume_handle":"{{var:handle}}"}),
                "resumed",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let middle = middle_that_crashes_after_its_worker_reported(&world, &done);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    seed_offered_workers(
        &world,
        &script(vec![
            text("the work is done"),
            Step::WriteFile {
                path: done,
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
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[lead_log]);
    let rows = read_jsonl(&role_paths(&world, "middle").1);
    let outcome = &row(&rows, "join")["outcomes"][0];
    assert_eq!(outcome["label"], "helper", "{outcome}");
    assert_eq!(outcome["candidate"], LARGE, "{outcome}");
    Ok(())
}
