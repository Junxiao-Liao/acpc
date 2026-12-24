
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::connect;
use acpc_e2e::fake_acp_spec::{
    AttachScript, CostSpec, FakeCapabilities, FakeControlSpec, FakeModelSpec, FakeOptionSpec,
    McpCallStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::resolve_acpc_bin;
use anyhow::{Context, ensure};
use serde_json::{Value, json};
use acpc_e2e::tui_support::{DOWN, ENTER, ESC, exit_tui, mouse_click, mouse_drag_rows, settle, wait_screen};

const COLS: u16 = 110;
const ROWS: u16 = 32;
const COMPOSER: &str = "Type a message · / commands · @ files";
const PAGE_UP: &[u8] = b"\x1b[5~";
const ALT_WORKERS: &[u8] = b"\x1bw";

fn effort_options(values: &[&str]) -> Vec<FakeOptionSpec> {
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

fn mock_controls() -> FakeControlSpec {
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

fn role_paths(world: &AcpcWorld, role: &str) -> (String, String, String) {
    (
        world.path(&format!("{role}.log")).display().to_string(),
        world.path(&format!("{role}.jsonl")).display().to_string(),
        world.path(&format!("{role}.pid")).display().to_string(),
    )
}

fn base_scenario(world: &AcpcWorld, role: &str) -> Scenario {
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

fn attach_script(session_id: &str) -> AttachScript {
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

fn lead_scenario(world: &AcpcWorld, prompts: Vec<PromptScript>) -> Scenario {
    let mut scenario = base_scenario(world, "lead");
    scenario.capabilities.mcp_http = true;
    scenario.repeat_last_prompt = true;
    scenario.attach = Some(attach_script("sess-lead"));
    scenario.prompts = prompts;
    scenario
}

fn middle_scenario(world: &AcpcWorld, prompts: Vec<PromptScript>) -> Scenario {
    let mut scenario = base_scenario(world, "middle");
    scenario.capabilities.mcp_http = true;
    scenario.repeat_last_prompt = true;
    scenario.prompts = prompts;
    scenario
}

fn worker_scenario(world: &AcpcWorld, steps: Vec<Step>) -> Scenario {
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

fn main_scenario(world: &AcpcWorld) -> Scenario {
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

fn usage(used: u64, size: u64, amount: f64) -> Step {
    Step::Usage {
        used,
        size,
        cost: Some(CostSpec {
            amount,
            currency: "USD".into(),
        }),
    }
}

fn lead_usage() -> Step {
    usage(256, 2000, 0.01)
}

fn worker_usage() -> Step {
    usage(128, 1000, 0.002)
}

fn delegate(label: &str, task: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({"label": label, "task": task}),
        record_as: Some("delegate".into()),
        ..McpCallStep::default()
    })
}

fn delegate_batch(tasks: &[(&str, &str)]) -> Step {
    let entries: Vec<Value> = tasks
        .iter()
        .map(|(label, task)| json!({"label": label, "task": task}))
        .collect();
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments: json!({"tasks": entries}),
        record_as: Some("delegate".into()),
        ..McpCallStep::default()
    })
}

fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

fn lead_scripts_single(task: &str, final_text: &str) -> Vec<PromptScript> {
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

fn worker_thought() -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "agent_thought_chunk",
            "messageId": "worker-thought",
            "content": {"type": "text", "text": "worker inspects the task"},
        }),
    }
}

fn worker_tool(status: &str) -> Step {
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

fn worker_success_steps(delay_ms: u64) -> Vec<Step> {
    let mut steps = vec![worker_thought(), worker_tool("running"), worker_usage()];
    if delay_ms > 0 {
        steps.push(Step::Delay { ms: delay_ms });
    }
    steps.push(worker_tool("completed"));
    steps.push(text("worker-done({{model}}): ok"));
    steps.push(finish());
    steps
}

fn seed_harnesses(world: &AcpcWorld, scenarios: &[(&str, &Scenario, bool)]) {
    for (id, scenario, default) in scenarios {
        world.seed_fake_harness_as(id, scenario, *default);
    }
}

async fn mark_worker_consumer(world: &AcpcWorld) -> anyhow::Result<()> {
    let connection = connect(&world.data_dir).await?;
    connection
        .execute(
            "UPDATE harnesses SET consumer_subscription = 1 WHERE harness_id = 'worker'",
            (),
        )
        .await?;
    Ok(())
}

fn spawn_tui(
    world: &AcpcWorld,
    extra_args: &[&str],
    cols: u16,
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
        ROWS,
    )
}

async fn type_prompt(pty: &PtySessionHandle, value: &str) -> anyhow::Result<()> {
    settle(800).await;
    pty.write_str(value)?;
    pty.write(ENTER)?;
    Ok(())
}

async fn exit_success(pty: PtySessionHandle, label: &str) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    ensure!(
        outcome.status.success(),
        "{label} exited with {:?}",
        outcome.status
    );
    Ok(())
}

async fn wait_for(
    pty: &PtySessionHandle,
    label: &str,
    timeout_secs: u64,
    predicate: impl Fn(&str) -> bool,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let screen = pty.screen_text();
        if predicate(&screen) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for {label}; screen:\n{screen}");
        }
        settle(100).await;
    }
}

fn char_prefix(line: &str, count: usize) -> String {
    line.chars().take(count).collect()
}

fn char_suffix(line: &str, skip: usize) -> String {
    line.chars().skip(skip).collect()
}

fn assert_logs_clean(world: &AcpcWorld, roles: &[&str]) {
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

fn run_plain(
    world: &AcpcWorld,
    extra_args: &[&str],
    input: &str,
    timeout_secs: u64,
) -> anyhow::Result<(i32, String, String)> {
    let mut command = std::process::Command::new(resolve_acpc_bin());
    command
        .arg("--cwd")
        .arg(&world.workspace)
        .arg("--data-dir")
        .arg(&world.data_dir);
    for arg in extra_args {
        command.arg(arg);
    }
    let mut child = command
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()?;
    use std::io::Write;
    child
        .stdin
        .as_mut()
        .context("plain stdin missing")?
        .write_all(input.as_bytes())?;
    drop(child.stdin.take());
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        match child.try_wait()? {
            Some(_) => {
                let output = child.wait_with_output()?;
                return Ok((
                    output.status.code().unwrap_or(-1),
                    String::from_utf8_lossy(&output.stdout).into_owned(),
                    String::from_utf8_lossy(&output.stderr).into_owned(),
                ));
            }
            None if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
            None => {
                let _ = child.kill();
                anyhow::bail!("plain mode did not exit within {timeout_secs}s");
            }
        }
    }
}

#[tokio::test]
async fn interactive_orchestration_with_worker_model() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("check pty", "lead-final: results synthesis"),
    );
    let worker = worker_scenario(&world, worker_success_steps(0));
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let (code, stdout, stderr) = run_plain(
        &world,
        &[
            "--plain",
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        "first orchestrated turn\n",
        20,
    )?;
    ensure!(code == 0, "interactive orchestration failed: {stderr}");
    ensure!(
        stderr.contains("consumer_subscription"),
        "missing consumer ToS warning: {stderr}"
    );
    ensure!(
        stderr.contains("worker-done(model-beta)"),
        "missing per-tier model worker output on stderr: {stderr}"
    );
    ensure!(
        !stdout.contains("worker-done(model-beta)"),
        "worker scoped activity polluted the answer stream: {stdout}"
    );
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn worker_tree_ui() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("check pty", "lead-final: results synthesis"),
    );
    let worker = worker_scenario(&world, worker_success_steps(800));
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let flags = &[
        "--harness",
        "lead",
        "--worker",
        "worker",
        "--worker-model",
        "model-beta",
        "--allow-automated-workers",
    ];
    let pty = spawn_tui(&world, flags, COLS)?;
    type_prompt(&pty, "a5 tree").await?;
    wait_screen(&pty, "worker tool", 8).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "running");
    wait_screen(&pty, "lead-final:", 8).await?;
    wait_for(&pty, "worker anchor terminal state", 8, |screen| {
        screen
            .lines()
            .any(|line| line.contains('✓') && line.contains("Worker · helper"))
    })
    .await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let left: Vec<String> = lines.iter().map(|line| char_prefix(line, 74)).collect();
    let right: Vec<String> = lines.iter().map(|line| char_suffix(line, 75)).collect();
    assert!(
        left.iter().any(|line| line.contains('✓')
            && line.contains("Worker · helper")
            && line.contains("check pty")
            && line.contains("1 tool")),
        "inline worker anchor missing:\n{screen}"
    );
    assert!(
        left.iter()
            .any(|line| line.contains('↳') && line.contains("worker-done")),
        "inline worker activity detail missing:\n{screen}"
    );
    let standalone: Vec<&String> = left
        .iter()
        .filter(|line| line.trim() == "worker-done(model-beta): ok")
        .collect();
    assert_eq!(
        standalone.len(),
        1,
        "worker report missing or duplicated in transcript:\n{screen}"
    );
    assert!(
        !left
            .iter()
            .any(|line| line.contains("worker-done") && line.contains("lead/")),
        "worker answer attributed to the lead:\n{screen}"
    );
    let row_pattern = regex::Regex::new(r"\d+s").expect("regex");
    assert!(
        right
            .iter()
            .any(|part| part.contains("Worker · helper") && row_pattern.is_match(part)),
        "right workers HUD row missing:\n{screen}"
    );
    assert!(
        right.iter().any(|part| part.contains("128/1000")),
        "worker scoped usage missing from HUD:\n{screen}"
    );
    assert!(
        screen.contains("ctx 256/2000"),
        "lead context usage missing from footer:\n{screen}"
    );
    assert!(
        screen.contains("0.0120 USD"),
        "rolled-up tree cost missing from footer:\n{screen}"
    );

    settle(9000).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("│ Workers") || format!("\n{screen}").contains("\n Workers"),
        "workers pane auto-hid despite topology visibility:\n{screen}"
    );

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Live activity", 5).await?;
    for marker in [
        "Worker · helper",
        "worker/model-beta/medium",
        "ctx 128/1000",
        "Task",
        "Timeline",
        "Dispatched",
        "Reported",
        "worker inspects the task",
        "worker tool",
        "[completed]",
        "worker-done",
    ] {
        acpc_e2e::tui_support::assert_screen(&pty, marker);
    }
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;

    let screen = pty.screen_text();
    let mut target: Option<(u16, u16)> = None;
    for (row, line) in screen.lines().enumerate() {
        if let Some(col) = line.find('↳')
            && line.contains("worker-done")
        {
            target = Some((col as u16 + 1, row as u16 + 1));
            break;
        }
    }
    let (click_col, click_row) = target.context("clickable inline worker anchor missing")?;
    pty.write(&mouse_click(click_col, click_row))?;
    wait_screen(&pty, "Live activity", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;

    let screen = pty.screen_text();
    let mut worker_row: Option<u16> = None;
    for (row, line) in screen.lines().enumerate() {
        if char_suffix(line, 75).contains("Worker · hel") {
            worker_row = Some(row as u16 + 1);
            break;
        }
    }
    let worker_row = worker_row.context("workers pane row missing for drag probe")?;
    pty.write(&mouse_drag_rows(78, worker_row, 105, worker_row + 3))?;
    settle(500).await;
    let screen = pty.screen_text();
    let copied = regex::Regex::new(r"Copied \((\d+) line\(s\), (\d+) chars\)")
        .expect("regex")
        .captures(&screen)
        .context("workers pane drag produced no copy toast")?;
    let drag_lines: usize = copied[1].parse()?;
    let drag_chars: usize = copied[2].parse()?;
    assert!(
        drag_lines <= 4,
        "drag escaped the workers pane rows: {}\n{screen}",
        &copied[0]
    );
    assert!(
        drag_chars <= drag_lines * 36,
        "dragged text leaked outside the workers pane: {}\n{screen}",
        &copied[0]
    );
    exit_success(pty, "A5 worker tree TUI").await?;

    let replay_flags = &[
        "--worker",
        "worker",
        "--worker-model",
        "model-beta",
        "--allow-automated-workers",
        "--continue",
    ];
    let pty = spawn_tui(&world, replay_flags, COLS)?;
    wait_screen(&pty, "Worker · helper", 6).await?;
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "Worker · hel");
    pty.write(ENTER)?;
    wait_screen(&pty, "worker/model-beta/medium", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "check pty");
    acpc_e2e::tui_support::assert_screen(&pty, "worker-done(model-beta): ok");
    pty.write(ESC)?;
    settle(200).await;
    exit_success(pty, "A5 replayed worker tree TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn failure_status() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("fail worker", "lead-final: results synthesis"),
    );
    let worker = worker_scenario(
        &world,
        vec![
            worker_thought(),
            worker_tool("running"),
            worker_usage(),
            worker_tool("completed"),
            finish(),
        ],
    );
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "a5 failure").await?;
    wait_screen(&pty, "failed", 9).await?;
    wait_screen(&pty, COMPOSER, 9).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    assert!(
        lines
            .iter()
            .any(|line| line.contains("Worker · hel") && line.contains('×')),
        "failed worker did not use the failure glyph:\n{screen}"
    );
    assert!(
        !lines.iter().any(|line| line.contains("✓ Worker · hel")),
        "failed worker rendered as done:\n{screen}"
    );
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "orchestration answer was empty", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "failed");
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    exit_success(pty, "A5 failure TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn worker_approval_origin() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("approval worker", "lead-final: results synthesis"),
    );
    let mut steps = vec![Step::Permission(acpc_e2e::fake_acp_spec::PermissionStep {
        id: "worker-permission".into(),
        title: "worker mutating tool".into(),
        expect_outcome: Some("selected".into()),
        ..acpc_e2e::fake_acp_spec::PermissionStep::default()
    })];
    steps.extend(worker_success_steps(0));
    let worker = worker_scenario(&world, steps);
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "a5 approval").await?;
    wait_screen(&pty, "Approval needed · Worker · helper", 8).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "worker mutating tool");
    acpc_e2e::tui_support::assert_screen(&pty, "approval required");
    settle(350).await;
    pty.write_str("y")?;
    wait_screen(&pty, "lead-final:", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;
    exit_success(pty, "A5 approval TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn anchor_cap_and_failure_priority() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        vec![
            script(vec![
                lead_usage(),
                delegate_batch(&[
                    ("w1", "batch task 1"),
                    ("w2", "batch task 2"),
                    ("w3", "batch task 3"),
                    ("w4", "batch task 4"),
                ]),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "ACPC SUBAGENT UPDATE".into(),
                },
                lead_usage(),
                delegate("w5", "fail worker"),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "ACPC SUBAGENT UPDATE".into(),
                },
                lead_usage(),
                text("lead-final: results synthesis"),
                finish(),
            ]),
        ],
    );
    let worker = worker_scenario(
        &world,
        vec![
            worker_thought(),
            worker_tool("running"),
            worker_usage(),
            worker_tool("completed"),
            Step::Chunks {
                pieces: vec!["batch-done: {{task}}".into()],
                message_id: Some("{{task}}".into()),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate": "agent_message",
                    "messageId": "fail worker",
                    "content": Value::Null,
                }),
            },
            finish(),
        ],
    );
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "a5 batch").await?;
    wait_screen(&pty, "lead-final:", 10).await?;
    wait_screen(&pty, COMPOSER, 10).await?;
    wait_for(&pty, "failed worker terminal rows", 6, |screen| {
        let left: Vec<String> = screen.lines().map(|line| char_prefix(line, 76)).collect();
        left.iter().any(|line| line.contains("· w5 failed"))
            && left.iter().any(|line| line.contains("worker 'w5' failed"))
    })
    .await?;
    let mut found_anchor = {
        let screen = pty.screen_text();
        screen
            .lines()
            .map(|line| char_prefix(line, 76))
            .any(|line| line.contains("× Worker · w5"))
    };
    for _ in 0..10 {
        if found_anchor {
            break;
        }
        pty.write(PAGE_UP)?;
        settle(120).await;
        let screen = pty.screen_text();
        if screen
            .lines()
            .map(|line| char_prefix(line, 76))
            .any(|line| line.contains("× Worker · w5"))
        {
            found_anchor = true;
        }
    }
    let screen = pty.screen_text();
    assert!(
        found_anchor,
        "failed worker anchor missing from transcript scrollback:\n{screen}"
    );
    let pane_workers: usize = ["w1", "w2", "w3", "w4", "w5"]
        .iter()
        .filter(|name| {
            screen
                .lines()
                .any(|line| line.contains(&format!("Worker · {name}")))
        })
        .count();
    assert_eq!(
        pane_workers, 5,
        "workers pane does not track all batch workers:\n{screen}"
    );
    assert!(
        screen.lines().any(|line| line.contains("× Worker · w5")),
        "failed worker not marked in workers pane:\n{screen}"
    );
    exit_success(pty, "A5 anchor cap TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}

#[tokio::test]
async fn three_tier_and_narrow_strip() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("check pty", "lead-final: results synthesis"),
    );
    let middle = middle_scenario(
        &world,
        vec![
            script(vec![delegate("helper", "nested check"), finish()]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "ACPC SUBAGENT UPDATE".into(),
                },
                text("middle-done: ok"),
                finish(),
            ]),
        ],
    );
    let worker = worker_scenario(&world, worker_success_steps(800));
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("middle", &middle, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--middle",
            "middle",
            "--middle-model",
            "model-alpha",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        80,
    )?;
    type_prompt(&pty, "a5 nested").await?;
    wait_screen(&pty, "lead-final:", 9).await?;
    wait_screen(&pty, COMPOSER, 20).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let hud_start = lines
        .iter()
        .position(|line| line.trim() == "Workers")
        .unwrap_or(0);
    let hud_lines: Vec<(usize, &str)> = lines
        .iter()
        .enumerate()
        .skip(hud_start + 1)
        .map(|(index, line)| (index, *line))
        .collect();
    let middle_rows: Vec<(usize, &str)> = hud_lines
        .iter()
        .copied()
        .filter(|(_, line)| line.contains("Middle · helper"))
        .collect();
    let worker_rows: Vec<(usize, &str)> = hud_lines
        .iter()
        .copied()
        .filter(|(_, line)| line.contains("Worker · helper"))
        .collect();
    assert!(
        !middle_rows.is_empty() && !worker_rows.is_empty(),
        "3-tier worker rows missing:\n{screen}"
    );
    let (middle_row, middle_line) = middle_rows[0];
    let (worker_row, worker_line) = worker_rows[0];
    assert!(
        worker_row > middle_row,
        "worker row is not tree-ordered below middle:\n{screen}"
    );
    assert!(
        worker_line.find("Worker · helper").unwrap_or(0)
            > middle_line.find("Middle · helper").unwrap_or(0),
        "nested worker row is not indented below middle:\n{screen}"
    );
    wait_screen(&pty, "128/1000", 9).await?;

    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "middle/model-alpha/medium", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "worker/model-beta/medium", 5).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "nested check");
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    exit_success(pty, "A5 narrow 3-tier TUI").await?;
    assert_logs_clean(&world, &["lead", "middle", "worker"]);
    Ok(())
}
