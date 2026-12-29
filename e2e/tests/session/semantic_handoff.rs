use acpc_e2e::acpc_world::split_earlier_conversation;
use acpc_e2e::acpc_world::{AcpcWorld, parse_jsonl};
use acpc_e2e::fake_acp_spec::{ElicitStep, PromptScript, Scenario, Step, finish, text};
use acpc_e2e::process::CliSession;
use serde_json::{Value, json};

const SECRET: &str = "synthetic-handoff-tool-input";
const SOURCE_ANSWER: &str = "source answer";
const TARGET_ANSWER: &str = "target answer";
const HANDOFF_PREFIX: &str = include_str!("../../../core/prompts/handoff/handoff_prefix.md");
const REPLAY_HEADER: &str = include_str!("../../../core/prompts/handoff/replay_header.md");

fn script(expected: Option<&str>, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: expected.map(str::to_owned),
        ack: None,
        steps,
    }
}

fn record_harness(world: &AcpcWorld, id: &str, mut scenario: Scenario, default: bool) {
    scenario.session_id = format!("{id}-native");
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
    let text = std::fs::read_to_string(violations).unwrap_or_default();
    assert!(text.is_empty(), "{id} fixture violations: {text}");
    Ok(parse_jsonl(&std::fs::read_to_string(
        world.path(&format!("{id}.jsonl")),
    )?))
}

fn messages<'a>(records: &'a [Value], kind: &str) -> Vec<&'a Value> {
    records.iter().filter(|row| row["kind"] == kind).collect()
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

fn seed_handoff_harnesses(world: &AcpcWorld) {
    let mut source = Scenario::v1();
    source.prompts = vec![
        script(
            Some("hello"),
            vec![
                Step::Elicit(ElicitStep {
                    id: "storage-decision".into(),
                    mode: "form".into(),
                    message: "Choose the storage approach".into(),
                    requested_schema: Some(decision_schema()),
                    expect_action: Some("accept".into()),
                    expect_content: Some(json!({"approach":"use sqlite"})),
                    ..ElicitStep::default()
                }),
                Step::Update {
                    update: json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":"read-fixture",
                        "title":"Read src/lib.rs",
                        "kind":"read",
                        "status":"completed",
                        "locations":[{"path":"src/lib.rs"}],
                        "rawInput":{"path":"src/lib.rs"}
                    }),
                },
                Step::Update {
                    update: json!({
                        "sessionUpdate":"plan",
                        "entries":[
                            {"content":"Inspect storage layer","status":"completed"},
                            {
                                "content":"Harden session cache",
                                "status":"in_progress",
                                "priority":"high"
                            }
                        ]
                    }),
                },
                Step::Update {
                    update: json!({
                        "sessionUpdate":"tool_call",
                        "toolCallId":"edit-fixture",
                        "title":"Edit src/main.rs",
                        "kind":"edit",
                        "status":"failed",
                        "locations":[{"path":"src/main.rs"}],
                        "rawInput":{"path":"src/main.rs","secret":SECRET},
                        "rawOutput":{"error":"permission denied writing src/main.rs"}
                    }),
                },
                text(SOURCE_ANSWER),
                finish(),
            ],
        ),
        script(Some("continue"), vec![text(SOURCE_ANSWER), finish()]),
    ];
    record_harness(world, "source", source, true);
    let mut target = Scenario::v1();
    target.prompts = vec![script(None, vec![text(TARGET_ANSWER), finish()])];
    record_harness(world, "target", target, false);
}

fn assert_handoff_artifact(world: &AcpcWorld) -> anyhow::Result<()> {
    let target = records(world, "target")?;
    let prompts = messages(&target, "prompt");
    assert_eq!(prompts.len(), 1, "{target:?}");
    let (bootstrap, message) =
        split_earlier_conversation(prompts[0]["text"].as_str().expect("target prompt"));
    assert_eq!(message, "continue");
    assert!(
        !bootstrap.contains(SECRET),
        "secret tool input leaked into enriched handoff"
    );
    let artifact_json = bootstrap
        .strip_prefix(&format!("{HANDOFF_PREFIX}{REPLAY_HEADER}"))
        .expect("handoff template prefix");
    let artifact: Value = serde_json::from_str(artifact_json)?;
    assert!(
        serde_json::to_vec(&artifact)?.len() <= 100_000,
        "handoff artifact exceeded its deterministic budget"
    );
    let evidence = &artifact["evidence"];
    assert_eq!(evidence["objective"], "hello");
    let decisions = evidence["decisions"].as_array().expect("decision digest");
    assert_eq!(
        decisions,
        &[json!({
            "prompt":"Choose the storage approach",
            "outcome":"accepted",
            "answers":[{"question":"Storage approach","answer":"use sqlite"}]
        })],
        "answered decision missing: {evidence}"
    );
    let files = evidence["touched_files"]
        .as_array()
        .expect("touched file digest");
    assert_eq!(
        files,
        &[
            json!({"path":"src/lib.rs","action":"read"}),
            json!({"path":"src/main.rs","action":"edited"}),
        ],
        "touched files missing: {evidence}"
    );
    let plan = evidence["active_plan"]
        .as_array()
        .expect("active plan digest");
    for (content, status) in [
        ("Inspect storage layer", "completed"),
        ("Harden session cache", "in_progress"),
    ] {
        assert!(
            plan.iter()
                .any(|entry| entry["content"] == content && entry["status"] == status),
            "plan entry {content}/{status} missing: {evidence}"
        );
    }
    let errors = evidence["open_errors"]
        .as_array()
        .expect("tool error digest");
    assert_eq!(
        errors,
        &[json!({
            "source":"Edit src/main.rs",
            "kind":"edit",
            "paths":["src/main.rs"],
            "error":"permission denied writing src/main.rs"
        })],
        "redacted detailed tool error missing: {evidence}"
    );
    Ok(())
}

#[tokio::test]
async fn handoff_carries_tool_errors_files_plan_and_decisions() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_handoff_harnesses(&world);
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "source"]);
    let mut terminal = CliSession::spawn_command(command)?;
    terminal.wait_stderr("Session: ", 1, 10).await?;
    terminal.send_line("hello").await?;
    terminal.wait_stderr("Question:", 1, 10).await?;
    terminal
        .send_line("/answer {\"approach\":\"use sqlite\"}")
        .await?;
    terminal.wait_stdout(SOURCE_ANSWER, 1, 10).await?;
    terminal.send_line("/switch target").await?;
    terminal.wait_stderr("Harness: target", 1, 10).await?;
    terminal.send_line("continue").await?;
    terminal.wait_stdout(TARGET_ANSWER, 1, 10).await?;
    let outcome = terminal.wait_exit(10).await?;
    assert!(
        outcome.success(),
        "enriched handoff process failed: {}",
        outcome.stderr
    );
    assert_handoff_artifact(&world)?;
    Ok(())
}

const LONG_HISTORY_TURNS: usize = 7;
const LONG_PLAN_STEPS: usize = 60;

fn failed_edit(turn_marker: &str, index: usize) -> Step {
    let path = format!("src/{}/{index}.rs", "nested/".repeat(20));
    Step::Update {
        update: json!({
            "sessionUpdate":"tool_call",
            "toolCallId":format!("edit-{index}"),
            "title":format!("Edit {index}"),
            "kind":"edit",
            "status":"failed",
            "locations":[{"path":path}],
            "rawOutput":{"error":format!("{turn_marker} {}", "failure detail ".repeat(12))}
        }),
    }
}

fn long_plan() -> Step {
    let entries = (0..LONG_PLAN_STEPS)
        .map(|index| {
            json!({
                "content":format!("step {index} {}", "plan detail ".repeat(20)),
                "status":if index < LONG_PLAN_STEPS - 3 { "completed" } else { "pending" }
            })
        })
        .collect::<Vec<_>>();
    Step::Update {
        update: json!({"sessionUpdate":"plan","entries":entries}),
    }
}

fn seed_long_history(world: &AcpcWorld) {
    let mut source = Scenario::v1();
    source.repeat_last_prompt = true;
    let mut steps = vec![long_plan()];
    steps.extend((0..5).map(|index| failed_edit("{{prompt_text}}", index)));
    steps.extend([text("answer to {{prompt_text}}"), finish()]);
    source.prompts = vec![script(None, steps)];
    record_harness(world, "source", source, true);
    let mut target = Scenario::v1();
    target.prompts = vec![script(None, vec![text(TARGET_ANSWER), finish()])];
    record_harness(world, "target", target, false);
}

#[tokio::test]
async fn oversized_handoff_keeps_the_newest_history_and_unfinished_plan() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_long_history(&world);
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "source"]);
    let mut terminal = CliSession::spawn_command(command)?;
    terminal.wait_stderr("Session: ", 1, 10).await?;
    for turn in 1..=LONG_HISTORY_TURNS {
        let context = "more context ".repeat(1_200);
        let request = format!("request {turn} {context}end of request {turn}");
        terminal.send_line(&request).await?;
        terminal
            .wait_stdout(&format!("answer to request {turn} "), 1, 10)
            .await?;
    }
    terminal.send_line("/switch target").await?;
    terminal.wait_stderr("Harness: target", 1, 10).await?;
    let next_message = "short next message";
    terminal.send_line(next_message).await?;
    terminal.wait_stdout(TARGET_ANSWER, 1, 10).await?;
    let outcome = terminal.wait_exit(10).await?;
    assert!(outcome.success(), "handoff failed: {}", outcome.stderr);

    let target = records(&world, "target")?;
    let prompt = messages(&target, "prompt")[0]["text"]
        .as_str()
        .expect("target prompt");
    assert!(prompt.len() <= 100_000, "{}", prompt.len());
    let (earlier, message) = split_earlier_conversation(prompt);
    assert_eq!(message, next_message);
    let bootstrap = earlier
        .strip_prefix(&format!("{HANDOFF_PREFIX}{REPLAY_HEADER}"))
        .expect("handoff template prefix")
        .to_owned();
    let artifact: Value = serde_json::from_str(&bootstrap)?;
    let evidence = &artifact["evidence"];
    let newest = |list: &str| {
        evidence[list]
            .as_array()
            .and_then(|items| items.last())
            .cloned()
            .unwrap_or_default()
    };
    let last_request = format!("request {LONG_HISTORY_TURNS} ");
    assert!(
        newest("recent_user_requests")
            .as_str()
            .is_some_and(|text| text.starts_with(&last_request)),
        "latest user request was dropped: {evidence}"
    );
    assert!(
        newest("recent_agent_messages")
            .as_str()
            .is_some_and(|text| text.ends_with(&format!("end of request {LONG_HISTORY_TURNS}"))),
        "latest agent message was dropped: {evidence}"
    );
    let plan = evidence["active_plan"].as_array().expect("active plan");
    assert!(
        plan.len() < LONG_PLAN_STEPS,
        "plan was not shortened: {evidence}"
    );
    for index in LONG_PLAN_STEPS - 3..LONG_PLAN_STEPS {
        assert!(
            plan.iter().any(|entry| entry["content"]
                .as_str()
                .is_some_and(|text| text.starts_with(&format!("step {index} ")))),
            "unfinished step {index} was dropped: {evidence}"
        );
    }
    Ok(())
}
