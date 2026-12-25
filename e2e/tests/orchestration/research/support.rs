pub use acpc_e2e::acpc_world::{AcpcWorld, Completed, run_capture};
pub use acpc_e2e::fake_acp_spec::{
    FakeVersion, McpCallStep, PermissionStep, PromptScript, Scenario, Step, VarExtraction, finish,
    text,
};
pub use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, prompt_file, read_jsonl, role_paths,
};
pub use serde_json::{Value, json};

pub const QUESTION: &str = "how tall is the tower";
pub const COMMAND: &str = "/deep-research how tall is the tower";
pub const WORKER_QUESTION: &str = "find the height of the tower";
pub const PAGE: &str = "https://example.com/tower";
pub const FACT: &str = "The tower is 330 metres tall.";

pub fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        steps,
        ..PromptScript::default()
    }
}

pub fn harness(world: &AcpcWorld, name: &str) -> Scenario {
    let (scenario, _, _) =
        orchestration_capability_scenario(world, name, FakeVersion::V1, true, true, false);
    scenario
}

pub fn call(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: tool.into(),
        arguments,
        record_as: Some(record_as.into()),
        ..McpCallStep::default()
    })
}

pub fn refused_call(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: tool.into(),
        arguments,
        record_as: Some(record_as.into()),
        expect_error: true,
        ..McpCallStep::default()
    })
}

pub fn set_plan(state: &str) -> Step {
    call(
        "set_plan",
        json!({"questions":[{"text":"How is it measured?","state":state}]}),
        "plan",
    )
}

pub fn page_opened(id: &str, url: &str, shown: &str) -> Step {
    tool_event(id, "fetch", &json!({"url":url}), shown)
}

pub fn tool_event(id: &str, kind: &str, input: &Value, shown: &str) -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate":"tool_call",
            "toolCallId":id,
            "title":format!("{kind} {id}"),
            "kind":kind,
            "status":"completed",
            "rawInput":input,
            "content":[{"type":"content","content":{"type":"text","text":shown}}],
        }),
    }
}

pub fn passage(url: &str, excerpt: &str) -> Value {
    json!({"url":url,"title":"The tower","excerpt":excerpt})
}

pub fn save(url: &str, excerpt: &str) -> Step {
    call("save_passage", passage(url, excerpt), "saved")
}

pub fn publish(body: &str) -> Step {
    call(
        "publish_report",
        json!({"title":"Height of the tower","body":body}),
        "published",
    )
}

pub fn delegate(task: &str) -> Step {
    call("delegate", json!({"task":task}), "delegate")
}

pub fn research_lead(scenario: &mut Scenario, scripts: Vec<PromptScript>) {
    scenario
        .prompts_by_task
        .insert(QUESTION.to_owned(), scripts);
}

pub fn researcher(scenario: &mut Scenario, task: &str, scripts: Vec<PromptScript>) {
    scenario.prompts_by_task.insert(task.to_owned(), scripts);
}

pub fn finding_researcher() -> Vec<PromptScript> {
    vec![script(vec![
        page_opened("open-1", PAGE, &format!("Facts\n\n{FACT} Built in 1889.")),
        save(PAGE, FACT),
        text("It is 330 metres tall [p1]."),
        finish(),
    ])]
}

pub fn reporting_lead(body: &str) -> Vec<PromptScript> {
    vec![
        script(vec![set_plan("open"), delegate(WORKER_QUESTION), finish()]),
        script(vec![
            set_plan("answered"),
            publish(body),
            text("The report is published."),
            finish(),
        ]),
    ]
}

pub fn research_command(
    world: &AcpcWorld,
    prompt: &str,
    extra: &[&str],
) -> tokio::process::Command {
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command
        .args(["--harness", "lead", "--cwd", &workspace, "--prompt", prompt])
        .args(extra)
        .current_dir(&world.workspace);
    command
}

pub async fn research(world: &AcpcWorld, extra: &[&str]) -> Completed {
    research_with_times(world, extra, &[]).await
}

pub async fn research_with_times(
    world: &AcpcWorld,
    extra: &[&str],
    times: &[(&str, &str)],
) -> Completed {
    let mut command = research_command(world, COMMAND, extra);
    command.envs(times.iter().copied());
    Box::pin(run_capture(&mut command, 30)).await
}

pub fn records(world: &AcpcWorld, role: &str) -> Vec<Value> {
    read_jsonl(&role_paths(world, role).1)
}

pub fn answers(rows: &[Value], kind: &str) -> Vec<Value> {
    rows.iter()
        .filter(|row| row["kind"] == kind)
        .map(|row| {
            let text = row["text"].as_str().expect("tool answer");
            serde_json::from_str(text).unwrap_or_else(|_| json!(text))
        })
        .collect()
}

pub async fn events(world: &AcpcWorld, completed: &Completed) -> Vec<Value> {
    let session = completed.session_id().expect("session id on stderr");
    world.replay_events(&session, None).await
}

pub fn parts<'a>(events: &'a [Value], part: &str) -> Vec<&'a Value> {
    events
        .iter()
        .filter(|event| event["kind"] == "orchestration_update")
        .map(|event| &event["update"])
        .filter(|update| update["sessionUpdate"] == "research_update" && update["part"] == part)
        .collect()
}
