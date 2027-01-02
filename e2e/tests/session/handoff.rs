use std::fs;
use std::path::Path;
use std::time::Duration;

use acpc_e2e::acpc_world::split_earlier_conversation;
use acpc_e2e::acpc_world::{AcpcWorld, harness_is_closed, parse_jsonl, session_notices};
use acpc_e2e::fake_acp_spec::{
    McpCallStep, PromptScript, RpcErrorSpec, Scenario, Step, finish, text,
};
use acpc_e2e::process::CliSession;
use acpc_e2e::waiting::wait_until;
use serde_json::{Value, json};

const SECRET: &str = "synthetic-handoff-tool-input";
const SOURCE_ANSWER: &str = "source answer";
const TARGET_ANSWER: &str = "target answer";
const FIXTURE_SUMMARY: &str = "fixture summary";
const HANDOFF_PREFIX: &str = include_str!("../../../core/prompts/handoff/handoff_prefix.md");
const REPLAY_HEADER: &str = include_str!("../../../core/prompts/handoff/replay_header.md");
const NEXT_STEP: &str = include_str!("../../../core/prompts/handoff/next_step.md");
const SUMMARIZE_PREFIX: &str = include_str!("../../../core/prompts/handoff/summarize_prefix.md");

const TIME_TO_STORE_THE_SUMMARY: Duration = Duration::from_secs(1);

fn script(expected: Option<&str>, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: expected.map(str::to_owned),
        ack: None,
        steps,
    }
}

fn record_harness(world: &AcpcWorld, id: &str, mut scenario: Scenario, default: bool) {
    scenario.session_id = format!("{id}-native");
    scenario.pid_file = Some(world.path(&format!("{id}.pid")).display().to_string());
    scenario.records_file = Some(world.path(&format!("{id}.jsonl")).display().to_string());
    scenario.log_file = Some(world.path(&format!("{id}.log")).display().to_string());
    scenario.record_prompts = true;
    scenario.record_session_params = true;
    scenario.expect_plain_mcp_boundary =
        !scenario.capabilities.mcp_http && !scenario.capabilities.mcp_stdio;
    world.seed_fake_harness_as(id, &scenario, default);
}

fn records(world: &AcpcWorld, id: &str) -> anyhow::Result<Vec<Value>> {
    let violations = world.path(&format!("{id}.log"));
    let text = if violations.exists() {
        fs::read_to_string(violations)?
    } else {
        String::new()
    };
    assert!(text.is_empty(), "{id} fixture violations: {text}");
    Ok(parse_jsonl(&fs::read_to_string(
        world.path(&format!("{id}.jsonl")),
    )?))
}

fn messages<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records.iter().filter(|row| row["kind"] == kind).collect()
}

fn prepare_source(world: &AcpcWorld) {
    let mut source = Scenario::v1();
    source.prompts = vec![
        script(
            Some("hello"),
            vec![
                Step::Update {
                    update: json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":"synthetic-tool",
                        "title":"Fixture tool",
                        "status":"failed",
                        "rawInput":{"secret":SECRET}
                    }),
                },
                text(SOURCE_ANSWER),
                finish(),
            ],
        ),
        script(Some("continue"), vec![text(SOURCE_ANSWER), finish()]),
    ];
    record_harness(world, "source", source, true);
}

async fn wait_for_the_summary(world: &AcpcWorld) -> anyhow::Result<()> {
    if !world.path("summarizer.jsonl.expected").exists() {
        return Ok(());
    }
    let process = world.path("summarizer.pid");
    wait_until(
        "the end of the harness that writes the summary",
        async || {
            anyhow::ensure!(
                process.exists() && harness_is_closed(&process),
                "{}",
                world.fixture_diagnostics()
            );
            Ok(())
        },
    )
    .await?;
    tokio::time::sleep(TIME_TO_STORE_THE_SUMMARY).await;
    Ok(())
}

async fn run_handoff(
    world: &AcpcWorld,
    succeeded: bool,
    extra: &[&str],
) -> anyhow::Result<Vec<Value>> {
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "source"])
        .args(extra);
    let mut terminal = CliSession::spawn_command(command)?;
    terminal.wait_stderr("Session: ", 1, 10).await?;
    terminal.send_line("hello").await?;
    terminal.wait_stdout(SOURCE_ANSWER, 1, 10).await?;
    terminal.send_line("/switch target").await?;
    terminal
        .wait_stderr(
            if succeeded {
                "Harness: target"
            } else {
                "The harness could not be switched:"
            },
            1,
            10,
        )
        .await?;
    wait_for_the_summary(world).await?;
    terminal.send_line("continue").await?;
    if succeeded {
        terminal.wait_stdout(TARGET_ANSWER, 1, 10).await?;
    } else {
        terminal.wait_stdout(SOURCE_ANSWER, 2, 10).await?;
    }
    let outcome = terminal.wait_exit(10).await?;
    assert!(
        outcome.success(),
        "handoff process failed: {}",
        outcome.stderr
    );
    let id = acpc_e2e::session_id_from_stderr(&outcome.stderr).expect("logical session ID");
    let events = world.replay_events(&id, None).await;
    assert!(events.iter().all(|event| event["logical_session_id"] == id));
    let prompts: Vec<_> = events
        .iter()
        .filter(|row| row["kind"] == "prompt_submitted")
        .map(|row| &row["text"])
        .collect();
    assert_eq!(prompts, [&json!("hello"), &json!("continue")]);
    Ok(events)
}

fn evidence() -> Value {
    json!({
        "objective":"hello",
        "decisions":[],
        "touched_files":[],
        "active_plan":[],
        "open_items":[],
        "verification":[],
        "recent_user_requests":["hello"],
        "recent_agent_messages":[SOURCE_ANSWER],
        "open_errors":[{"source":"Fixture tool","error":"failed"}],
        "workspace_status":null,
        "workspace_diff_summary":null,
        "worker_outcomes":[],
        "next_step":NEXT_STEP.trim(),
    })
}

fn assert_evidence_boundary(input: &str, prefix: &str, expected: &Value) -> anyhow::Result<()> {
    assert!(
        !input.contains(SECRET),
        "raw tool input leaked into handoff model context"
    );
    let Some(json) = input.strip_prefix(prefix) else {
        anyhow::bail!("missing handoff template prefix: {input:?}");
    };
    assert_eq!(&serde_json::from_str::<Value>(json)?, expected);
    Ok(())
}

fn seed_summarizer(world: &AcpcWorld, returns_text: bool, rpc_error: bool) {
    let mut summarizer = Scenario::v1();
    summarizer.prompts = vec![script(
        None,
        if returns_text {
            vec![text(FIXTURE_SUMMARY), finish()]
        } else {
            vec![finish()]
        },
    )];
    if rpc_error {
        summarizer.prompt_error = Some(RpcErrorSpec {
            code: -32000,
            message: "fixture summary RPC failure".into(),
            data: None,
        });
    }
    record_harness(world, "summarizer", summarizer, false);
    fs::write(world.path("summarizer.jsonl.expected"), "").expect("mark the summary as expected");
}

fn seed_handoff_target(world: &AcpcWorld, use_system_prompt: bool) {
    let mut target = if use_system_prompt {
        Scenario::v2()
    } else {
        Scenario::v1()
    };
    target.capabilities.system_prompt = use_system_prompt;
    target.capabilities.additional_directories = !use_system_prompt;
    target
        .prompts
        .push(script(None, vec![text(TARGET_ANSWER), finish()]));
    record_harness(world, "target", target, false);
}

async fn configure_handoff(world: &AcpcWorld) {
    for args in [
        &["config", "add-dir", "shared"][..],
        &["config", "add-dir", "unmounted"][..],
        &[
            "config",
            "handoff",
            "--summarize-with",
            "summarizer",
            "--minimum-events",
            "1",
        ][..],
    ] {
        let configured = world.run_in(args, &world.workspace, 10).await;
        assert!(
            configured.success(),
            "handoff fixture config failed: {configured:?}"
        );
    }
}

fn assert_target_received_handoff(
    world: &AcpcWorld,
    shared: &Path,
    use_system_prompt: bool,
) -> anyhow::Result<()> {
    let target = records(world, "target")?;
    let [new] = messages(&target, "session_new")[..] else {
        anyhow::bail!("expected one target session: {target:?}");
    };
    assert_eq!(new["system_text"], "", "{new}");
    let summary = if use_system_prompt {
        assert!(new["additional_directories"].is_null());
        assert_eq!(new["mcp_servers_present"], false);
        json!(FIXTURE_SUMMARY)
    } else {
        let expected = dunce::canonicalize(shared)?;
        assert_eq!(new["additional_directories"], json!([expected]));
        assert_eq!(new["mcp_servers_present"], true);
        assert_eq!(new["mcp_servers"], json!([]));
        Value::Null
    };
    let [prompt] = messages(&target, "prompt")[..] else {
        anyhow::bail!("expected one target prompt: {target:?}");
    };
    assert_eq!(prompt["session_id"], "target-native");
    let (artifact, message) =
        split_earlier_conversation(prompt["text"].as_str().expect("target prompt"));
    assert_eq!(message, "continue");
    assert_evidence_boundary(
        artifact,
        &format!("{HANDOFF_PREFIX}{REPLAY_HEADER}"),
        &json!({"evidence":evidence(),"summary":summary}),
    )?;
    Ok(())
}

fn assert_handoff_events(events: &[Value]) {
    let handoff_index = events
        .iter()
        .position(|event| event["kind"] == "handoff_compiled")
        .expect("handoff event");
    assert_eq!(events[handoff_index]["from_harness"], "source");
    assert_eq!(events[handoff_index]["to_harness"], "target");
    assert_eq!(events[handoff_index]["summarized"], false);
    assert_eq!(events[handoff_index + 1]["kind"], "harness_bound");
    assert_eq!(events[handoff_index + 1]["harness_id"], "target");
    assert_eq!(
        events[handoff_index + 1]["native_session_id"],
        "target-native"
    );
}

async fn handoff_to_target(use_system_prompt: bool, summary_rpc_error: bool) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    prepare_source(&world);
    let shared = world.workspace.join("shared");
    fs::create_dir(&shared)?;
    seed_summarizer(&world, use_system_prompt, summary_rpc_error);
    seed_handoff_target(&world, use_system_prompt);
    configure_handoff(&world).await;
    let events = run_handoff(&world, true, &[]).await?;
    assert_target_received_handoff(&world, &shared, use_system_prompt)?;
    let summary_records = records(&world, "summarizer")?;
    assert_eq!(messages(&summary_records, "session_new").len(), 1);
    let [summarizer_prompt] = messages(&summary_records, "prompt")[..] else {
        anyhow::bail!("expected one summary prompt: {summary_records:?}");
    };
    assert_eq!(summarizer_prompt["session_id"], "summarizer-native");
    assert_evidence_boundary(
        summarizer_prompt["text"].as_str().expect("summary prompt"),
        SUMMARIZE_PREFIX,
        &evidence(),
    )?;
    assert_handoff_events(&events);
    let told = |start: &str| {
        session_notices(&events)
            .iter()
            .any(|notice| notice.starts_with(start))
    };
    assert_eq!(
        told("The summary of the conversation was handed over too"),
        use_system_prompt,
        "{events:?}"
    );
    assert_eq!(
        told("Handed over without a summary: "),
        !use_system_prompt,
        "{events:?}"
    );
    let unmounted = world.workspace.join("unmounted");
    let notice = if use_system_prompt {
        let shared = dunce::canonicalize(&shared)?;
        format!(
            "This harness cannot use the additional folders: {}, {}",
            shared.display(),
            unmounted.display()
        )
    } else {
        format!("Additional folders not found: {}", unmounted.display())
    };
    assert!(session_notices(&events).contains(&notice.as_str()));
    Ok(())
}

#[tokio::test]
async fn the_next_message_carries_the_handoff_and_its_summary() -> anyhow::Result<()> {
    handoff_to_target(true, false).await
}

#[tokio::test]
async fn the_handoff_goes_without_a_summary_that_is_empty() -> anyhow::Result<()> {
    handoff_to_target(false, false).await
}

#[tokio::test]
async fn rejected_handoff_keeps_the_source_bound() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    prepare_source(&world);
    let mut target = Scenario::v1();
    target.session_new_error = Some(RpcErrorSpec {
        code: -32000,
        message: "fixture refusal".into(),
        data: None,
    });
    record_harness(&world, "target", target, false);
    let events = run_handoff(&world, false, &[]).await?;
    assert!(events.iter().all(|row| {
        row["kind"] != "handoff_compiled"
            && !(row["kind"] == "harness_bound" && row["harness_id"] == "target")
    }));
    let target = records(&world, "target")?;
    assert_eq!(messages(&target, "session_new").len(), 1);
    assert!(messages(&target, "prompt").is_empty());
    let source = records(&world, "source")?;
    let prompts = messages(&source, "prompt");
    assert_eq!(prompts.len(), 2);
    assert_eq!(prompts[1]["session_id"], "source-native");
    assert_eq!(prompts[1]["text"], "continue");
    Ok(())
}

#[tokio::test]
async fn the_handoff_goes_without_a_summary_that_failed() -> anyhow::Result<()> {
    handoff_to_target(false, true).await
}

fn seed_orchestrated_handoff(world: &AcpcWorld) {
    let mut source = Scenario::v2();
    source.capabilities.mcp_http = true;
    source.prompts = vec![
        script(
            None,
            vec![
                Step::ExpectPromptContains {
                    text: "<user_task>\nhello\n</user_task>".into(),
                },
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[{"task":"worker task","label":"helper"}]}),
                    ..McpCallStep::default()
                }),
                finish(),
            ],
        ),
        script(
            None,
            vec![
                Step::ExpectPromptContains {
                    text: "orchestration worker report".into(),
                },
                text(SOURCE_ANSWER),
                finish(),
            ],
        ),
    ];
    record_harness(world, "source", source, true);
    let mut worker = Scenario::v1();
    worker.prompts = vec![script(
        None,
        vec![
            Step::ExpectPromptContains {
                text: "<user_task>\nworker task\n</user_task>".into(),
            },
            text("orchestration worker report"),
            finish(),
        ],
    )];
    record_harness(world, "worker", worker, false);
    let mut target = Scenario::v2();
    target.capabilities.system_prompt = true;
    target.capabilities.mcp_http = true;
    target.prompts = vec![script(None, vec![text(TARGET_ANSWER), finish()])];
    record_harness(world, "target", target, false);
}

fn assert_worker_evidence(artifact: &Value) {
    let recent = artifact["evidence"]["recent_agent_messages"]
        .as_array()
        .expect("handoff evidence messages");
    assert!(recent.iter().any(|message| message == SOURCE_ANSWER));
    assert!(
        recent
            .iter()
            .filter_map(Value::as_str)
            .any(|message| message.starts_with("Worker ")
                && message.ends_with(": orchestration worker report"))
    );
    let outcomes = artifact["evidence"]["worker_outcomes"]
        .as_array()
        .expect("handoff worker outcomes");
    assert!(
        outcomes.iter().any(|outcome| {
            outcome["worker"] == "helper"
                && outcome["status"].is_string()
                && outcome["summary"]
                    .as_str()
                    .is_some_and(|summary| summary.contains("orchestration worker report"))
        }),
        "worker outcome missing from handoff evidence: {}",
        artifact["evidence"]
    );
}

fn assert_worker_report_precedes_handoff(events: &[Value]) {
    let report_index = events
        .iter()
        .position(|row| {
            row["kind"] == "orchestration_update"
                && row["update"]["sessionUpdate"] == "session_message"
        })
        .expect("worker report event");
    let handoff_index = events
        .iter()
        .position(|row| row["kind"] == "handoff_compiled")
        .expect("handoff event");
    assert!(report_index < handoff_index);
    assert_eq!(events[handoff_index + 1]["kind"], "harness_bound");
    assert_eq!(events[handoff_index + 1]["harness_id"], "target");
}

#[tokio::test]
async fn orchestrated_handoff_preserves_the_worker_report_and_target_delegation()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_orchestrated_handoff(&world);
    let events = run_handoff(
        &world,
        true,
        &["--worker", "worker", "--allow-automated-workers"],
    )
    .await?;
    let worker = records(&world, "worker")?;
    assert_eq!(messages(&worker, "prompt").len(), 1);
    let source = records(&world, "source")?;
    let [first, join] = messages(&source, "prompt")[..] else {
        anyhow::bail!("expected one user prompt and one join: {source:?}");
    };
    assert_eq!(
        first["text"]
            .as_str()
            .expect("lead prompt")
            .matches("<delegation_instructions>")
            .count(),
        1
    );
    assert!(
        join["text"]
            .as_str()
            .expect("join prompt")
            .contains("orchestration worker report")
    );
    let target = records(&world, "target")?;
    let [new] = messages(&target, "session_new")[..] else {
        anyhow::bail!("expected one target session: {target:?}");
    };
    assert_eq!(new["system_prompt_mode"], "append");
    assert_eq!(new["mcp_servers"][0]["type"], "http");
    let system = new["system_text"]
        .as_str()
        .expect("orchestrated target system prompt");
    assert!(
        system.contains(include_str!("../../../core/prompts/delegation/channel_mcp.md").trim())
    );
    let [prompt] = messages(&target, "prompt")[..] else {
        anyhow::bail!("expected one target prompt: {target:?}");
    };
    let (artifact, _) = split_earlier_conversation(prompt["text"].as_str().expect("target prompt"));
    let artifact = artifact
        .strip_prefix(&format!("{HANDOFF_PREFIX}{REPLAY_HEADER}"))
        .expect("handoff templates");
    let artifact: Value = serde_json::from_str(artifact)?;
    assert_worker_evidence(&artifact);
    assert_worker_report_precedes_handoff(&events);
    Ok(())
}
