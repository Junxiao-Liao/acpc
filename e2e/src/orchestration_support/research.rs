use std::path::Path;

pub use crate::acpc_world::{AcpcWorld, Completed, run_capture};
pub use crate::fake_acp_spec::{
    AttachScript, ElicitStep, FakeVersion, McpCallStep, PermissionStep, PromptScript, Scenario,
    Step, VarExtraction, finish, text,
};
pub use crate::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, prompt_file, read_jsonl, role_paths,
};
pub use serde_json::{Value, json};

pub const QUESTION: &str = "how tall is the tower";
pub const COMMAND: &str = "/deep-research how tall is the tower";
pub const WORKER_QUESTION: &str = "find the height of the tower";
pub const PLANNED_QUESTION: &str = "How is it measured?";
pub const PAGE: &str = "https://example.com/tower";
pub const FACT: &str = "The tower is 330 metres tall.";

pub fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        steps,
        ..PromptScript::default()
    }
}

pub fn harness(world: &AcpcWorld, name: &str) -> Scenario {
    let (mut scenario, _, _) =
        orchestration_capability_scenario(world, name, FakeVersion::V1, true, true, false);
    checker(&mut scenario, "I cannot decide this.");
    scenario
}

pub fn attachable(world: &AcpcWorld) -> Scenario {
    let mut scenario = harness(world, "lead");
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    scenario
}

pub fn checker(scenario: &mut Scenario, answer: &str) {
    scenario.prompts = vec![script(vec![text(answer), finish()])];
}

pub type CheckedStatement<'a> = (&'a str, &'a str, &'a str, &'a [&'a str]);

pub fn check_task(passages: &[(&str, &str)], statements: &[CheckedStatement<'_>]) -> String {
    let passages: serde_json::Map<String, Value> = passages
        .iter()
        .map(|(id, excerpt)| ((*id).to_owned(), json!({"address":PAGE,"text":excerpt})))
        .collect();
    let statements: Vec<Value> = statements
        .iter()
        .zip(1..)
        .map(|((context, text, rest, passages), number)| {
            json!({"number":number,"context":context,"text":text,"rest":rest,"passages":passages})
        })
        .collect();
    let payload = json!({"passages":passages,"statements":statements}).to_string();
    prompt_file("research/check_task.md")
        .trim()
        .replace("{{payload}}", &payload)
}

pub fn task_of_continued_run(added_by_user: &[&str]) -> String {
    let payload = json!({
        "request":QUESTION,
        "added_by_user":added_by_user,
        "plan":[{"text":PLANNED_QUESTION,"state":"open"}],
        "passages":[{"id":"p1","title":"The tower","address":PAGE,"text":FACT}],
    });
    prompt_file("research/continue_run.md")
        .trim()
        .replace("{{payload}}", &payload.to_string())
}

pub fn answer_check(scenario: &mut Scenario, task: &str, steps: Vec<Step>) {
    scenario
        .prompts_by_task
        .insert(task.to_owned(), vec![script(steps)]);
}

pub fn check_tasks(world: &AcpcWorld, role: &str) -> Vec<String> {
    records(world, role)
        .into_iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str().map(str::to_owned))
        .filter(|text| text.starts_with("Check these statements."))
        .map(|text| text.trim().to_owned())
        .collect()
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
        json!({"questions":[{"text":PLANNED_QUESTION,"state":state}]}),
        "plan",
    )
}

pub fn wait_file(path: &Path) -> Step {
    Step::WaitFile {
        path: path.display().to_string(),
        timeout_ms: Some(15_000),
    }
}

pub fn mark(path: &Path) -> Step {
    Step::WriteFile {
        path: path.display().to_string(),
        content: "reached".into(),
    }
}

pub fn asks_for_page(id: &str, url: &str, allowed: bool) -> Step {
    Step::Permission(PermissionStep {
        id: id.into(),
        tool_call: Some(json!({
            "toolCallId":id,
            "title":format!("Fetch {url}"),
            "kind":"fetch",
            "rawInput":{"url":url},
        })),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(if allowed { "once" } else { "deny" }.into()),
        ..PermissionStep::default()
    })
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
    Step::McpCall(McpCallStep {
        tool: "save_passage".into(),
        arguments: passage(url, excerpt),
        record_as: Some("saved".into()),
        thinking_ms: 100,
        ..McpCallStep::default()
    })
}

fn report(body: &str) -> Value {
    json!({"title":"Height of the tower","body":body})
}

pub fn publish(body: &str) -> Step {
    call("publish_report", report(body), "published")
}

pub fn publish_in_vain(body: &str) -> Step {
    refused_call("publish_report", report(body), "refused")
}

pub fn delegate(task: &str) -> Step {
    call("delegate", json!({"tasks":[{"task":task}]}), "delegate")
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
    let mut command = research_alone_command(world, prompt, extra);
    if !extra
        .iter()
        .any(|argument| argument.starts_with("--worker"))
    {
        command.args(["--worker", "lead"]);
    }
    command
}

pub fn research_alone_command(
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

pub fn steps(events: &[Value]) -> Vec<Value> {
    parts(events, "step")
        .into_iter()
        .map(|step| step["step"].clone())
        .collect()
}

pub fn citations(events: &[Value]) -> Vec<Value> {
    parts(events, "report")[0]["citations"]
        .as_array()
        .expect("citations")
        .clone()
}

pub fn parts<'a>(events: &'a [Value], part: &str) -> Vec<&'a Value> {
    events
        .iter()
        .filter(|event| event["kind"] == "orchestration_update")
        .map(|event| &event["update"])
        .filter(|update| update["sessionUpdate"] == "research_update" && update["part"] == part)
        .collect()
}
