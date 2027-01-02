use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths,
};
use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed},
    fake_acp_spec::{
        AttachScript, ExtractPromptStep, FakeVersion, McpCallStep, PromptScript, RpcErrorSpec,
        Scenario, Step, finish, text,
    },
    process::CliSession,
};
use anyhow::Context;
use serde_json::{Value, json};

const FINAL_ANSWER: &str = "lead recovered from worker failure";
const RPC_DETAIL: &str = "fixture model is unavailable";
const ERROR_TITLE: &str = "fixture could not answer";
const ERROR_DETAIL: &str = "no model configured for this worker";
const INFO_NOTICE: &str = "fixture info notice should not enter the report";

#[derive(Clone, Copy)]
enum Failure {
    Start,
    Crash,
    Empty,
    ExitBeforeInitialize,
}

fn failing_worker_lead_prompts() -> Vec<PromptScript> {
    vec![
        PromptScript {
            expect_text: Some("check a failing worker".into()),
            ack: None,
            steps: vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"label":"helper","task":"check one fixture"}]}),
                    record_as: Some("delegation".into()),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        },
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
                text(FINAL_ANSWER),
                finish(),
            ],
        },
    ]
}

fn script_worker_failure(worker: &mut Scenario, failure: Failure) {
    match failure {
        Failure::ExitBeforeInitialize => {}
        Failure::Start => {
            worker.session_new_error = Some(RpcErrorSpec {
                code: -32000,
                message: "fixture refused session startup".into(),
                data: Some(json!({"detail":RPC_DETAIL})),
            });
        }
        Failure::Crash => {
            worker.prompts = vec![PromptScript {
                expect_text: Some("check one fixture".into()),
                ack: None,
                steps: vec![Step::Exit { code: 9 }],
            }];
        }
        Failure::Empty => {
            worker.prompts = vec![PromptScript {
                expect_text: Some("check one fixture".into()),
                ack: None,
                steps: vec![
                    Step::Notice {
                        severity: "info".into(),
                        title: INFO_NOTICE.into(),
                        description: None,
                    },
                    Step::Notice {
                        severity: "error".into(),
                        title: ERROR_TITLE.into(),
                        description: Some(ERROR_DETAIL.into()),
                    },
                    finish(),
                ],
            }];
        }
    }
}

fn seed_failing_worker(
    world: &AcpcWorld,
    worker: &Scenario,
    failure: Failure,
) -> anyhow::Result<()> {
    if matches!(failure, Failure::ExitBeforeInitialize) {
        let absent = world.path("absent-worker-scenario.json");
        acpc_e2e::seed_harness(
            &world.data_dir,
            "worker",
            &acpc_e2e::resolve_fake_acp_bin(),
            &[],
            &[(
                "ACPC_FAKE_SCENARIO_FILE".into(),
                absent.display().to_string(),
            )],
            false,
        )?;
    } else {
        world.seed_fake_harness_as("worker", worker, false);
    }
    Ok(())
}

fn started_worker_handle(lead_rows: &[Value]) -> anyhow::Result<String> {
    let delegation = lead_rows
        .iter()
        .find(|row| row["kind"] == "delegation")
        .context("missing delegation response")?;
    assert_eq!(delegation["is_error"], false);
    assert!(delegation["rpc_error"].is_null());
    let payload: Value = serde_json::from_str(
        delegation["text"]
            .as_str()
            .context("missing delegate payload")?,
    )?;
    let delegates = payload["delegated"]
        .as_array()
        .context("missing delegated workers")?;
    assert_eq!(delegates.len(), 1);
    assert_eq!(delegates[0]["handle"], "helper");
    assert_eq!(delegates[0]["state"], "starting");
    delegates[0]["handle"]
        .as_str()
        .map(str::to_owned)
        .context("missing worker handle")
}

fn joined_failure_report<'a>(lead_rows: &'a [Value], handle: &str) -> anyhow::Result<&'a str> {
    let joins: Vec<_> = lead_rows
        .iter()
        .filter(|row| row["kind"] == "join")
        .collect();
    assert_eq!(joins.len(), 1);
    let outcomes = joins[0]["payload"]["outcomes"]
        .as_array()
        .context("missing joined outcomes")?;
    assert_eq!(outcomes.len(), 1);
    let outcome = &outcomes[0];
    assert_eq!(outcome["handle"], handle);
    assert_eq!(outcome["label"], "helper");
    assert_eq!(outcome["status"], "failed");
    outcome["report"].as_str().context("missing failure report")
}

fn assert_failure_report(report: &str, failure: Failure) {
    match failure {
        Failure::Start => {
            for marker in [
                "failed to start",
                "fixture refused session startup",
                RPC_DETAIL,
            ] {
                assert!(report.contains(marker), "missing {marker:?} in {report:?}");
            }
        }
        Failure::Crash => {
            assert!(report.contains("exited with code 9"), "{report}");
            assert!(!report.contains("failed to start"), "{report}");
        }
        Failure::ExitBeforeInitialize => {
            assert!(report.contains("failed to start"), "{report}");
            assert!(
                report.contains("harness connection closed")
                    || report.contains("exited with code")
                    || report.contains("failed to write harness input"),
                "{report}"
            );
        }
        Failure::Empty => {
            for marker in ["answer was empty", ERROR_TITLE, ERROR_DETAIL] {
                assert!(report.contains(marker), "missing {marker:?} in {report:?}");
            }
            assert!(!report.contains(INFO_NOTICE), "{report}");
        }
    }
}

fn assert_worker_launch(world: &AcpcWorld, worker_rows: &[Value], failure: Failure) {
    assert_eq!(
        worker_rows
            .iter()
            .filter(|row| row["kind"] == "session_new")
            .count(),
        match failure {
            Failure::ExitBeforeInitialize => 0,
            Failure::Crash => 2,
            Failure::Start | Failure::Empty => 1,
        }
    );
    let prompts: Vec<_> = worker_rows
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .collect();
    assert_eq!(
        prompts.len(),
        match failure {
            Failure::Start | Failure::ExitBeforeInitialize => 0,
            Failure::Crash => 2,
            Failure::Empty => 1,
        }
    );
    if !matches!(failure, Failure::ExitBeforeInitialize) {
        assert!(harness_is_closed(&role_paths(world, "worker").2));
    }
}

fn assert_single_terminal_failure(replay: &[Value]) {
    assert_eq!(
        replay
            .iter()
            .filter(|row| row["kind"] == "prompt_finished")
            .count(),
        1
    );
    let failed: Vec<_> = replay
        .iter()
        .filter(|row| {
            let event = &row["update"];
            row["kind"] == "orchestration_update"
                && event["sessionUpdate"] == "subagent_update"
                && event["title"] == "helper"
                && event["state"]["state"] == "idle"
                && event["state"]["stopReason"] == "error"
        })
        .collect();
    assert_eq!(failed.len(), 1, "expected one terminal failure: {replay:?}");
}

async fn verify_failure(failure: Failure) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = failing_worker_lead_prompts();
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    script_worker_failure(&mut worker, failure);
    world.seed_fake_harness_as("lead", &lead, true);
    seed_failing_worker(&world, &worker, failure)?;
    let completed = world
        .prompt_extra(
            "lead",
            "check a failing worker",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "lead did not recover: {completed:?}");
    assert_eq!(completed.stdout.trim(), FINAL_ANSWER);
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    let handle = started_worker_handle(&lead_rows)?;
    let report = joined_failure_report(&lead_rows, &handle)?;
    assert_failure_report(report, failure);
    let worker_rows = read_jsonl(&worker_records);
    assert_worker_launch(&world, &worker_rows, failure);
    let id = completed
        .session_id()
        .context("missing logical session id")?;
    let replay = world.replay_events(&id, None).await;
    assert_single_terminal_failure(&replay);
    Ok(())
}

#[tokio::test]
async fn startup_rpc_error_reaches_lead_with_detail() -> anyhow::Result<()> {
    verify_failure(Failure::Start).await
}

#[tokio::test]
async fn worker_disconnect_reaches_lead_as_one_failure() -> anyhow::Result<()> {
    verify_failure(Failure::Crash).await
}

#[tokio::test]
async fn empty_worker_answer_reports_error_notice_but_not_info() -> anyhow::Result<()> {
    verify_failure(Failure::Empty).await
}

#[tokio::test]
async fn worker_exit_before_initialize_is_reported_as_start_failure() -> anyhow::Result<()> {
    verify_failure(Failure::ExitBeforeInitialize).await
}

#[tokio::test]
async fn a_lead_that_crashes_works_again_in_the_next_turn() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answers = |steps: Vec<Step>| PromptScript {
        expect_text: None,
        ack: None,
        steps,
    };
    let (mut lead, _, _) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompt_at_most_once = false;
    lead.attach = Some(AttachScript {
        steps: vec![
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            finish(),
        ],
        ..AttachScript::default()
    });
    lead.prompts_by_task = [
        ("first", vec![Step::Exit { code: 7 }]),
        ("second", vec![text(FINAL_ANSWER), finish()]),
    ]
    .map(|(task, steps)| (task.to_owned(), vec![answers(steps)]))
    .into();
    let (worker, _, _) = orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let mut command = world.command();
    command.current_dir(&world.workspace).args([
        "--plain",
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--allow-automated-workers",
    ]);
    let mut session = CliSession::spawn_command(command)?;
    session.send_line("first").await?;
    session.wait_stderr("exited with code 7", 1, 10).await?;
    session.send_line("second").await?;
    session.wait_stdout(FINAL_ANSWER, 1, 10).await?;
    session.wait_exit(10).await?;
    Ok(())
}
