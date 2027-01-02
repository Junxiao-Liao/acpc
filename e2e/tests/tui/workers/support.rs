pub use acpc_e2e::acpc_world::AcpcWorld;
pub use acpc_e2e::db_fixtures::connect;
pub use acpc_e2e::fake_acp_spec::{
    AttachScript, CostSpec, FakeCapabilities, FakeControlSpec, FakeModelSpec, FakeOptionSpec,
    McpCallStep, PromptScript, RpcErrorSpec, Scenario, Step, finish, text,
};
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::resolve_acpc_bin;
pub use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, RIGHT, UP, assert_screen, assert_screen_absent, clear_composer, exit_tui,
    mouse_click, mouse_drag_rows, press_and_wait_for_marked_row, press_and_wait_for_text,
    press_and_wait_until, press_and_wait_until_gone, settle, type_into_composer,
    wait_for_composer_text, wait_screen, wait_screen_clear, wait_until_screen,
};
pub use acpc_e2e::waiting::{LONGEST_WAIT, wait_until_early_answers_count};
pub use anyhow::{Context, ensure};
pub use serde_json::{Value, json};
pub use std::collections::BTreeMap;
pub use std::path::Path;
pub use std::time::{Duration, Instant};
pub const COLS: u16 = 110;
pub const ROWS: u16 = 32;
pub const COMPOSER: &str = "Type a message · / commands · @ files";
pub const PAGE_UP: &[u8] = b"\x1b[5~";
pub const END: &[u8] = b"\x1b[F";
pub const ALT_T: &[u8] = b"\x1bt";
pub const CTRL_O: &[u8] = b"\x0f";
pub const ALT_WORKERS: &[u8] = b"\x1bw";
pub const WORKERS_LIST: &str = "▸ Workers";
pub fn effort_options(values: &[&str]) -> Vec<FakeOptionSpec> {
    values
        .iter()
        .map(|value| FakeOptionSpec {
            value: (*value).into(),
            name: format!("{}{}", value[..1].to_uppercase(), &value[1..]),
            description: None,
            group: None,
        })
        .collect()
}
pub fn mock_controls() -> FakeControlSpec {
    let mut model_effort_options = BTreeMap::new();
    model_effort_options.insert(
        "model-alpha".to_owned(),
        effort_options(&["low", "medium", "high"]),
    );
    model_effort_options.insert(
        "model-beta".to_owned(),
        effort_options(&["low", "medium", "high", "xhigh"]),
    );
    model_effort_options.insert("model-orchestrator".to_owned(), Vec::new());
    FakeControlSpec {
        models: vec![
            FakeModelSpec {
                id: "model-alpha".into(),
                name: "Alpha Fast".into(),
                description: None,
            },
            FakeModelSpec {
                id: "model-beta".into(),
                name: "Beta Deep".into(),
                description: None,
            },
            FakeModelSpec {
                id: "model-orchestrator".into(),
                name: "Orchestrator".into(),
                description: None,
            },
        ],
        effort_options: effort_options(&["low", "medium", "high"]),
        model_effort_options,
        current_model: "model-alpha".into(),
        current_effort: "medium".into(),
        ..FakeControlSpec::default()
    }
}
pub fn role_paths(world: &AcpcWorld, role: &str) -> (String, String, String) {
    (
        world.path(&format!("{role}.log")).display().to_string(),
        world.path(&format!("{role}.jsonl")).display().to_string(),
        world.path(&format!("{role}.pid")).display().to_string(),
    )
}
pub fn base_scenario(world: &AcpcWorld, role: &str) -> Scenario {
    let (log, records, pid) = role_paths(world, role);
    let mut scenario = Scenario::v2().named(role).session(&format!("sess-{role}"));
    scenario.log_file = Some(log);
    scenario.records_file = Some(records);
    scenario.pid_file = Some(pid);
    scenario.record_session_params = true;
    scenario.record_prompts = true;
    scenario.record_environment = true;
    scenario.expect_delegation_env = Some(false);
    scenario.expect_env = vec![acpc_e2e::fake_acp_spec::EnvExpectation {
        name: acpc_e2e::acpc_world::CREDENTIAL_NAME.into(),
        value: acpc_e2e::acpc_world::CREDENTIAL_VALUE.into(),
    }];
    scenario.validate_prompt_shape = true;
    scenario.validate_turn_serial = true;
    scenario.capabilities = FakeCapabilities {
        system_prompt: true,
        ..FakeCapabilities::default()
    };
    scenario.controls = mock_controls();
    scenario
}
pub fn attach_script(session_id: &str) -> AttachScript {
    AttachScript {
        expect_session_id: Some(session_id.into()),
        steps: vec![
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            finish(),
        ],
        ..AttachScript::default()
    }
}
pub fn lead_scenario(world: &AcpcWorld, prompts: Vec<PromptScript>) -> Scenario {
    let mut scenario = base_scenario(world, "lead");
    scenario.capabilities.mcp_http = true;
    scenario.repeat_last_prompt = true;
    scenario.attach = Some(attach_script("sess-lead"));
    scenario.prompts = prompts;
    scenario
}
pub fn worker_scenario(world: &AcpcWorld, steps: Vec<Step>) -> Scenario {
    let mut scenario = base_scenario(world, "worker");
    scenario.expect_plain_mcp_boundary = true;
    scenario.prompt_at_most_once = true;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }];
    scenario
}
pub fn main_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = base_scenario(world, "main");
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo({{model}}): {{prompt_text}}"), finish()],
    }];
    scenario.repeat_last_prompt = true;
    scenario.attach = Some(attach_script("sess-main"));
    scenario
}
pub fn usage(used: u64, size: u64, amount: f64) -> Step {
    Step::Usage {
        used,
        size,
        cost: Some(CostSpec {
            amount,
            currency: "USD".into(),
        }),
    }
}
pub fn lead_usage() -> Step {
    usage(256, 2000, 0.01)
}
pub fn worker_usage() -> Step {
    usage(128, 1000, 0.002)
}
pub fn delegate(label: &str, task: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({"tasks":[{"label": label, "task": task}]}),
        record_as: Some("delegate".into()),
        ..McpCallStep::default()
    })
}
pub fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}
pub fn lead_scripts_single(task: &str, final_text: &str) -> Vec<PromptScript> {
    vec![
        script(vec![lead_usage(), delegate("helper", task), finish()]),
        script(vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT UPDATE".into(),
            },
            lead_usage(),
            text(final_text),
            finish(),
        ]),
    ]
}
pub fn worker_thought() -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "agent_thought_chunk",
            "messageId": "worker-thought",
            "content": {"type": "text", "text": "worker inspects the task"},
        }),
    }
}
pub fn worker_tool(status: &str) -> Step {
    let kind = if status == "running" {
        "tool_call"
    } else {
        "tool_call_update"
    };
    Step::Update {
        update: json!({
            "sessionUpdate": kind,
            "toolCallId": "worker-tool-1",
            "title": "worker tool",
            "status": status,
        }),
    }
}
pub fn wait_for_gate(gate: &Path) -> Step {
    Step::WaitFile {
        path: gate.display().to_string(),
        timeout_ms: None,
    }
}
fn worker_begins() -> Vec<Step> {
    vec![worker_thought(), worker_tool("running"), worker_usage()]
}
fn worker_succeeds() -> Vec<Step> {
    vec![
        worker_tool("completed"),
        text("worker-done({{model}}): ok"),
        finish(),
    ]
}
pub fn worker_success_steps() -> Vec<Step> {
    [worker_begins(), worker_succeeds()].concat()
}
pub fn worker_success_steps_after(gate: &Path) -> Vec<Step> {
    [
        worker_begins(),
        vec![wait_for_gate(gate)],
        worker_succeeds(),
    ]
    .concat()
}
pub fn seed_harnesses(world: &AcpcWorld, scenarios: &[(&str, &Scenario, bool)]) {
    for (id, scenario, default) in scenarios {
        world.seed_fake_harness_as(id, scenario, *default);
    }
}
pub async fn mark_worker_consumer(world: &AcpcWorld) -> anyhow::Result<()> {
    let connection = connect(&world.data_dir).await?;
    connection
        .execute(
            "UPDATE harnesses SET consumer_subscription = 1 WHERE harness_id = 'worker'",
            (),
        )
        .await?;
    Ok(())
}
pub fn spawn_tui(
    world: &AcpcWorld,
    extra_args: &[&str],
    cols: u16,
) -> anyhow::Result<PtySessionHandle> {
    spawn_sized_tui(world, extra_args, cols, ROWS)
}
pub fn spawn_sized_tui(
    world: &AcpcWorld,
    extra_args: &[&str],
    cols: u16,
    rows: u16,
) -> anyhow::Result<PtySessionHandle> {
    let mut args = vec![
        "--cwd".to_owned(),
        world.workspace.display().to_string(),
        "--data-dir".to_owned(),
        world.data_dir.display().to_string(),
    ];
    args.extend(extra_args.iter().map(|arg| (*arg).to_owned()));
    PtySession::spawn_sized(
        resolve_acpc_bin().to_str().context("UTF-8 binary")?,
        &args,
        &[],
        &world.workspace,
        cols,
        rows,
    )
}
pub async fn type_prompt(pty: &PtySessionHandle, value: &str) -> anyhow::Result<()> {
    wait_screen(pty, "Type a message", 20).await?;
    pty.write_str(value)?;
    pty.write(ENTER)?;
    Ok(())
}
pub async fn exit_success(pty: PtySessionHandle, label: &str) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    ensure!(
        outcome.status.success(),
        "{label} exited with {:?}",
        outcome.status
    );
    Ok(())
}
pub async fn wait_for_the_end_with(pty: &PtySessionHandle, answer: &str) -> anyhow::Result<String> {
    let awaited = format!("the answer {answer:?} and the end of the turn");
    wait_until_screen(pty, &awaited, |screen| {
        screen.contains(answer) && screen.contains(COMPOSER)
    })
    .await
}
pub async fn open_workers_list(pty: &PtySessionHandle) -> anyhow::Result<()> {
    press_and_wait_for_text(pty, ALT_WORKERS, WORKERS_LIST).await?;
    Ok(())
}
pub async fn leave_workers_list(pty: &PtySessionHandle) -> anyhow::Result<()> {
    press_and_wait_until_gone(pty, ESC, WORKERS_LIST).await?;
    Ok(())
}
pub fn char_prefix(line: &str, count: usize) -> String {
    line.chars().take(count).collect()
}
pub const CONVERSATION_COLS: usize = 74;
pub fn conversation_part(screen: &str) -> String {
    screen
        .lines()
        .map(|line| char_prefix(line, CONVERSATION_COLS))
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn conversation_without_folded_messages(screen: &str) -> String {
    conversation_part(screen)
        .lines()
        .filter(|line| !line.starts_with("  ▸ "))
        .collect::<Vec<_>>()
        .join("\n")
}
pub fn assert_logs_clean(world: &AcpcWorld, roles: &[&str]) {
    for role in roles {
        let path = world.path(&format!("{role}.log"));
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            text.is_empty(),
            "fixture violation in {}: {text}",
            path.display()
        );
    }
}
