use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ElicitStep, FakeVersion, McpCallStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use acpc_e2e::process::CliSession;
use serde_json::{Value, json};

const OBJECTIVE: &str = "choose the storage implementation";
const DECISION_ANSWER: &str = "use sqlite";
const DELEGATE_PROMPT: &str = "delegate now";
const WORKER_TASK: &str = "summarize the storage choice";
const WORKER_REPORT: &str = "worker context report";
const LEAD_FINAL: &str = "lead finished";

fn script(expected: Option<&str>, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: expected.map(str::to_owned),
        ack: None,
        steps,
    }
}

fn decision_schema() -> Value {
    json!({
        "type":"object",
        "title":"Implementation details",
        "properties":{
            "approach":{
                "type":"string",
                "enum":["use sqlite","use files"],
                "title":"Storage approach"
            }
        },
        "required":["approach"]
    })
}

fn lead(world: &AcpcWorld) -> (Scenario, std::path::PathBuf, std::path::PathBuf) {
    let (mut lead, log, records) = orchestration_scenario(world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![
        script(
            Some(OBJECTIVE),
            vec![
                Step::Elicit(ElicitStep {
                    id: "brief-decision".into(),
                    mode: "form".into(),
                    message: "Choose the storage approach".into(),
                    requested_schema: Some(decision_schema()),
                    expect_action: Some("accept".into()),
                    expect_content: Some(json!({"approach":DECISION_ANSWER})),
                    ..ElicitStep::default()
                }),
                text("decision recorded"),
                finish(),
            ],
        ),
        script(
            Some(DELEGATE_PROMPT),
            vec![
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"label":"helper","task":WORKER_TASK}),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        ),
        script(
            None,
            vec![
                Step::ExpectPromptContains {
                    text: WORKER_REPORT.into(),
                },
                text(LEAD_FINAL),
                finish(),
            ],
        ),
    ];
    (lead, log, records)
}

fn worker(world: &AcpcWorld) -> (Scenario, std::path::PathBuf, std::path::PathBuf) {
    let (mut worker, log, records) =
        orchestration_scenario(world, "worker", FakeVersion::V2, false);
    worker.capabilities.system_prompt = true;
    worker.prompts = vec![script(None, vec![text(WORKER_REPORT), finish()])];
    (worker, log, records)
}

async fn run_brief(disable_setting: bool) -> anyhow::Result<(AcpcWorld, Vec<Value>, Vec<Value>)> {
    let world = AcpcWorld::new();
    let (lead, lead_log, _) = lead(&world);
    let (worker, worker_log, worker_records) = worker(&world);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    if disable_setting {
        let configured = world
            .run_in(
                &[
                    "fusion",
                    "set",
                    "--include-session-brief",
                    "false",
                ],
                &world.workspace,
                10,
            )
            .await;
        assert!(
            configured.success(),
            "session-brief setting failed: {configured:?}"
        );
    }
    let mut command = world.command();
    command.current_dir(&world.workspace).args([
        "--plain",
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--allow-automated-workers",
    ]);
    let mut terminal = CliSession::spawn_command(command)?;
    terminal.wait_stderr("Session: ", 1, 10).await?;
    terminal.send_line(OBJECTIVE).await?;
    terminal.wait_stderr("Input requested:", 1, 10).await?;
    terminal
        .send_line("/answer {\"approach\":\"use sqlite\"}")
        .await?;
    terminal.wait_stdout("decision recorded", 1, 10).await?;
    terminal.send_line(DELEGATE_PROMPT).await?;
    terminal.wait_stdout(LEAD_FINAL, 1, 15).await?;
    let outcome = terminal.wait_exit(10).await?;
    assert!(
        outcome.success(),
        "session-context-brief run failed: {}",
        outcome.stderr
    );
    assert_logs_clean(&[lead_log, worker_log]);
    let worker_rows = read_jsonl(&worker_records);
    let events = world
        .replay_events(
            &acpc_e2e::session_id_from_stderr(&outcome.stderr).expect("logical session ID"),
            None,
        )
        .await;
    Ok((world, worker_rows, events))
}

fn assert_brief(system: &str) {
    let open = "<session_context_brief>";
    let close = "</session_context_brief>";
    let start = system
        .find(open)
        .expect("worker system prompt missing session context brief");
    let close_start = system[start..]
        .find(close)
        .map(|index| start + index)
        .expect("worker session context brief is not closed");
    let brief = &system[start..close_start + close.len()];
    assert!(
        brief.len() <= 2048,
        "session context brief exceeded 2 KiB: {}",
        brief.len()
    );
    for needle in [OBJECTIVE, "Storage approach", DECISION_ANSWER] {
        assert!(
            brief.contains(needle),
            "session context brief missing {needle:?}: {brief}"
        );
    }
    for leaked in ["decision recorded", LEAD_FINAL] {
        assert!(
            !brief.contains(leaked),
            "raw transcript text leaked into session context brief: {brief}"
        );
    }
}

async fn assert_worker_brief(disabled: bool) -> anyhow::Result<()> {
    let (_world, rows, events) = run_brief(disabled).await?;
    let news: Vec<&Value> = rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("session_new"))
        .collect();
    assert_eq!(news.len(), 1, "{rows:?}");
    let system = news[0]["system_text"]
        .as_str()
        .expect("worker system prompt");
    if disabled {
        assert!(
            !system.contains("<session_context_brief>"),
            "session context brief was not disabled: {system}"
        );
    } else {
        assert_brief(system);
    }
    let prompts: Vec<&Value> = rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("prompt"))
        .collect();
    assert_eq!(prompts.len(), 1, "{rows:?}");
    let task = prompts[0]["text"].as_str().expect("worker task prompt");
    assert_eq!(task, WORKER_TASK);
    assert!(
        !task.contains("<session_context_brief>"),
        "session context brief leaked into the user task: {task}"
    );
    assert!(
        events.iter().any(|event| {
            event["kind"] == "elicitation_resolved" && event["outcome"] == "accepted"
        }),
        "answered decision was not persisted: {events:?}"
    );
    Ok(())
}

#[tokio::test]
async fn delegated_worker_receives_bounded_session_context_brief() -> anyhow::Result<()> {
    assert_worker_brief(false).await
}

#[tokio::test]
async fn session_context_brief_setting_can_be_disabled() -> anyhow::Result<()> {
    assert_worker_brief(true).await
}
