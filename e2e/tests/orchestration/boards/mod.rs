pub mod channels;
pub mod host_routes;
pub mod lead_and_user;
pub mod lost_context;
pub mod pushed_posts;
pub mod received_posts;
pub mod reopened;
pub mod requests;
pub mod swarm;

use std::path::{Path, PathBuf};

use acpc_e2e::acpc_world::{AcpcWorld, Completed};
use acpc_e2e::fake_acp_spec::{
    FakeVersion, McpCallStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, read_jsonl, role_paths, wait_until_stored,
};
use serde_json::{Value, json};

pub(super) const BOARD: &str = "facts";
pub(super) const WITH_WORKERS: [&str; 3] = ["--worker", "worker", "--allow-automated-workers"];

pub(super) fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        steps,
        ..PromptScript::default()
    }
}

pub(super) fn call(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: tool.into(),
        arguments,
        record_as: Some(record_as.into()),
        ..McpCallStep::default()
    })
}

pub(super) fn refused(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: tool.into(),
        arguments,
        record_as: Some(record_as.into()),
        expect_error: true,
        ..McpCallStep::default()
    })
}

pub(super) fn mark(path: &Path) -> Step {
    Step::WriteFile {
        path: path.display().to_string(),
        content: "reached".into(),
    }
}

pub(super) fn wait(path: &Path) -> Step {
    Step::WaitFile {
        path: path.display().to_string(),
        timeout_ms: Some(20_000),
    }
}

pub(super) fn wait_until_received(world: &AcpcWorld, member: &str) -> Step {
    wait_until_stored(
        world,
        format!("SELECT COUNT(*) FROM board_post_recipients WHERE member = '{member}' AND pushed"),
    )
}

pub(super) fn member(name: &str) -> Value {
    json!({"label":name,"task":format!("{name} task"),"board":BOARD})
}

pub(super) fn lead(world: &AcpcWorld, first: Vec<Step>) -> Scenario {
    let (mut lead, _, _) =
        orchestration_capability_scenario(world, "lead", FakeVersion::V2, true, true, false);
    lead.prompts = vec![script(first), script(vec![text("all done"), finish()])];
    lead.repeat_last_prompt = true;
    lead
}

pub(super) fn workers(
    world: &AcpcWorld,
    version: FakeVersion,
    scripts: Vec<(&str, Vec<PromptScript>)>,
) -> Scenario {
    let (mut worker, _, _) =
        orchestration_capability_scenario(world, "worker", version, true, true, false);
    worker.prompts = vec![script(vec![text("no script"), finish()])];
    worker.prompts_by_task = scripts
        .into_iter()
        .map(|(name, prompts)| (format!("{name} task"), prompts))
        .collect();
    worker
}

pub(super) async fn run(
    world: &AcpcWorld,
    lead: &Scenario,
    worker: &Scenario,
    prompt: &str,
) -> Completed {
    world.seed_fake_harness_as("lead", lead, true);
    world.seed_fake_harness_as("worker", worker, false);
    let completed = world.prompt_extra("lead", prompt, &WITH_WORKERS).await;
    assert!(completed.success(), "the lead failed: {completed:?}");
    assert_logs_clean(&["lead", "worker"].map(|role| role_paths(world, role).0));
    completed
}

pub(super) fn records(world: &AcpcWorld, role: &str) -> Vec<Value> {
    read_jsonl(&role_paths(world, role).1)
}

pub(super) fn answer(rows: &[Value], kind: &str) -> String {
    rows.iter()
        .find(|row| row["kind"] == kind)
        .and_then(|row| row["text"].as_str())
        .unwrap_or_else(|| panic!("no {kind} in {rows:#?}"))
        .to_owned()
}

pub(super) fn json_answer(rows: &[Value], kind: &str) -> Value {
    let answer = answer(rows, kind);
    serde_json::from_str(&answer)
        .unwrap_or_else(|error| panic!("{kind} is not JSON: {error}: {answer}"))
}

pub(super) fn prompts(rows: &[Value]) -> Vec<&str> {
    rows.iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str())
        .collect()
}

pub(super) fn signals<const COUNT: usize>(
    world: &AcpcWorld,
    names: [&str; COUNT],
) -> [PathBuf; COUNT] {
    names.map(|name| world.path(&format!("signal-{name}")))
}
