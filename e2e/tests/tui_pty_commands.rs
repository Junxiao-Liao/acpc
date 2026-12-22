mod tui_support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::connect;
use acpc_e2e::fake_acp_spec::{
    AttachScript, ElicitStep, FakeControlSpec, FakeModelSpec, FakeOptionSpec, PromptScript,
    Scenario, Step, finish, state, text,
};
use acpc_e2e::pty::{PtyOutcome, PtySession, PtySessionHandle};
use serde_json::json;
use tui_support::{
    DOWN, ENTER, ESC, LEFT, TAB, UP, assert_screen, assert_screen_absent, close_overlay_with_esc,
    exit_tui, plain_text, settle, wait_screen, wait_screen_clear,
};

const COLS: u16 = 110;
const ROWS: u16 = 32;
const COMPOSER: &str = "Type a message · / commands · @ files";
const COMPOSER_OFFLINE: &str = "Type a message to start the session";
const TOPOLOGY: &str = "Topology & Delegation";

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

fn pty_mock_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("pty-session");
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.capabilities.system_prompt = true;
    scenario.controls = mock_controls();
    scenario
}

fn echo_prompt_script() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }
}

fn generic_echo_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![echo_prompt_script()];
    scenario.repeat_last_prompt = true;
    scenario
}

fn spawn_tui(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
        COLS,
        ROWS,
    )
}

fn seed_fake_harness_with_options(
    world: &AcpcWorld,
    id: &str,
    scenario: &Scenario,
    default: bool,
    consumer_subscription: bool,
    login_command: Option<&Path>,
) -> anyhow::Result<()> {
    let mut command = std::process::Command::new(acpc_e2e::resolve_acpc_bin());
    command
        .arg("--data-dir")
        .arg(&world.data_dir)
        .arg("harness")
        .arg("add")
        .arg(id)
        .arg(acpc_e2e::resolve_fake_acp_bin());
    for expectation in &scenario.expect_env {
        command
            .arg("--env")
            .arg(format!("{}={}", expectation.name, expectation.value));
    }
    let (key, value) = acpc_e2e::fake_acp_env(scenario);
    command.arg("--env").arg(format!("{key}={value}"));
    if consumer_subscription {
        command.arg("--consumer-subscription");
    }
    if let Some(login_command) = login_command {
        command
            .arg("--login-command")
            .arg(login_command.display().to_string());
    }
    if default {
        command.arg("--default");
    }
    let output = command.output()?;
    anyhow::ensure!(
        output.status.success(),
        "harness add {id} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn seed_python_trio(world: &AcpcWorld, scenario: &Scenario) -> anyhow::Result<()> {
    seed_fake_harness_with_options(world, "main", scenario, true, false, None)?;
    seed_fake_harness_with_options(world, "lead", scenario, false, false, None)?;
    seed_fake_harness_with_options(world, "worker", scenario, false, true, None)
}

fn write_mock_login(world: &AcpcWorld) -> anyhow::Result<PathBuf> {
    let path = world.path("mock-login");
    std::fs::write(
        &path,
        "#!/bin/sh\nprintf '%s\\n' 'Visit https://auth.example.invalid/device and enter code: ABCD-1234'\nsleep 1\nprintf '%s\\n' 'Authorized'\n",
    )?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    Ok(path)
}

async fn type_line(pty: &PtySessionHandle, value: &str) -> anyhow::Result<()> {
    pty.write_str(value)?;
    pty.write(ENTER)?;
    Ok(())
}

async fn exit_success(pty: PtySessionHandle, label: &str) -> anyhow::Result<PtyOutcome> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    anyhow::ensure!(
        outcome.status.success(),
        "{label} exited with {:?}",
        outcome.status
    );
    Ok(outcome)
}

async fn first_string(data_dir: &Path, sql: &str) -> anyhow::Result<Option<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next().await? {
        return Ok(Some(row.get::<String>(0)?));
    }
    Ok(None)
}

fn field_row(screen: &str, label: &str, hint: &str) -> String {
    screen
        .lines()
        .find(|line| line.contains(label) && line.contains(hint))
        .unwrap_or_default()
        .to_owned()
}

fn tail_chars(text: &str, count: usize) -> String {
    let skip = text.chars().count().saturating_sub(count);
    text.chars().skip(skip).collect()
}

async fn type_text(pty: &PtySessionHandle, value: &str) -> anyhow::Result<()> {
    for ch in value.chars() {
        pty.write_str(&ch.to_string())?;
        settle(40).await;
    }
    Ok(())
}

async fn clear_composer(pty: &PtySessionHandle, count: usize) -> anyhow::Result<()> {
    for _ in 0..count {
        pty.write(b"\x7f")?;
        settle(30).await;
    }
    Ok(())
}

fn slash_popup_row(screen: &str, command: &str) -> String {
    for line in screen.lines() {
        let stripped = line.trim().trim_start_matches(['│', '▸']).trim();
        let prefixed = stripped.len() > command.len()
            && stripped.starts_with(command)
            && stripped.as_bytes()[command.len()] == b' ';
        if stripped == command || prefixed {
            return stripped.to_owned();
        }
    }
    String::new()
}

fn conversation_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![
        echo_prompt_script(),
        PromptScript {
            expect_text: Some("code sample".into()),
            ack: None,
            steps: vec![
                text("here is code:\n```python\nprint('hello')\n```\ndone"),
                finish(),
            ],
        },
        echo_prompt_script(),
    ];
    scenario.repeat_last_prompt = true;
    scenario
}

fn question_bare_schema() -> serde_json::Value {
    json!({
        "type": "object",
        "required": ["q_b", "q_a"],
        "properties": {
            "q_b": {
                "type": "string",
                "title": "Bee question?",
                "oneOf": [
                    {"const": "b1", "title": "Bee one"},
                    {"const": "b2", "title": "Bee two"},
                ],
            },
            "q_a": {
                "type": "string",
                "title": "Ay question?",
                "oneOf": [
                    {"const": "a1", "title": "Ay one"},
                    {"const": "a2", "title": "Ay two"},
                ],
            },
            "q_d": {
                "type": "string",
                "title": "Dee question?",
                "oneOf": [
                    {"const": "d1", "title": "Dee one"},
                    {"const": "d2", "title": "Dee two"},
                ],
            },
            "q_c": {
                "type": "string",
                "title": "Cee question?",
                "oneOf": [
                    {"const": "c1", "title": "Cee one"},
                    {"const": "c2", "title": "Cee two"},
                ],
            },
        },
    })
}

fn module05_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = pty_mock_scenario(world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.attach = Some(AttachScript {
        expect_session_id: Some("pty-session".into()),
        steps: vec![state("idle"), finish()],
        ..AttachScript::default()
    });
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("detail test".into()),
            ack: None,
            steps: vec![
                Step::Update {
                    update: json!({
                        "sessionUpdate": "agent_thought_chunk",
                        "messageId": "detail-thought",
                        "content": {"type": "text", "text": "thinking deeply about the detail test"},
                    }),
                },
                Step::Update {
                    update: json!({
                        "sessionUpdate": "tool_call",
                        "toolCallId": "detail-tool-1",
                        "title": "run shell",
                        "status": "completed",
                        "rawInput": {"command": "echo detail-output"},
                        "rawOutput": {"output": "detail-output-visible-only-in-full-mode"},
                    }),
                },
                text("detail done"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("markdown link".into()),
            ack: None,
            steps: vec![
                text(
                    "# See [tmp/plan/02-head.md](file:///home/user/tmp/plan/02-head.md) details\n\n- [tmp/plan/01-file.md](file:///home/user/tmp/plan/01-file.md) — preserving @ on accept",
                ),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("question bare".into()),
            ack: None,
            steps: vec![
                Step::Elicit(ElicitStep {
                    id: "pty-question-bare".into(),
                    mode: "form".into(),
                    message: "Bare ordering probe".into(),
                    requested_schema: Some(question_bare_schema()),
                    expect_action: Some("accept".into()),
                    expect_content: Some(json!({
                        "q_b": "b1",
                        "q_a": "a1",
                        "q_d": "d1",
                        "q_c": "c1",
                    })),
                    ..ElicitStep::default()
                }),
                text("bare:b1:a1:d1:c1"),
                finish(),
            ],
        },
    ];
    scenario
}

#[derive(Debug)]
struct SessionLineageRow {
    logical_session_id: String,
    parent_session_id: Option<String>,
    fork_seq: Option<i64>,
}

async fn session_lineage(data_dir: &Path) -> anyhow::Result<Vec<SessionLineageRow>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT logical_session_id, parent_session_id, fork_seq FROM sessions ORDER BY created_at_ms",
            (),
        )
        .await?;
    let mut lineage = Vec::new();
    while let Some(row) = rows.next().await? {
        lineage.push(SessionLineageRow {
            logical_session_id: row.get::<String>(0)?,
            parent_session_id: row.get::<Option<String>>(1)?,
            fork_seq: row.get::<Option<i64>>(2)?,
        });
    }
    Ok(lineage)
}

#[tokio::test]
async fn connect_login_flow() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    let login_command = write_mock_login(&world)?;
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, Some(&login_command))?;
    seed_fake_harness_with_options(&world, "lead", &scenario, false, false, None)?;
    seed_fake_harness_with_options(&world, "worker", &scenario, false, true, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen(&pty, "3 client(s)", 5).await?;
    settle(300).await;
    for _ in 0..3 {
        pty.write(DOWN)?;
        settle(100).await;
    }
    pty.write_str("l")?;
    wait_screen(&pty, "ABCD-1234", 5).await?;
    wait_screen(&pty, "Harness login completed", 6).await?;
    pty.write(ESC)?;
    settle(300).await;
    pty.write(ESC)?;
    settle(300).await;
    let outcome = exit_success(pty, "connect login TUI").await?;
    let output = plain_text(&outcome.output);
    anyhow::ensure!(
        output.contains("https://auth.example.invalid/device") && output.contains("ABCD-1234"),
        "device flow details never rendered in the login view: {}",
        tail_chars(&output, 600)
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn tiers_inline_controls() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let records_file = world.path("config-records.jsonl");
    let mut scenario = pty_mock_scenario(&world);
    scenario.records_file = Some(records_file.display().to_string());
    scenario.record_config_options = true;
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("warm up".into()),
            ack: None,
            steps: vec![text("echo(model-alpha): warm up"), finish()],
        },
        PromptScript {
            expect_text: Some("effort probe".into()),
            ack: None,
            steps: vec![text("effort(low)"), finish()],
        },
    ];
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "warm up").await?;
    wait_screen(&pty, "echo(model-alpha): warm up", 8).await?;

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    wait_screen(&pty, "Harness Defaults", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    settle(300).await;
    pty.write(TAB)?;
    settle(250).await;
    pty.write(ENTER)?;
    settle(400).await;
    assert_screen(&pty, "● main");
    pty.write(DOWN)?;
    settle(120).await;
    pty.write(ENTER)?;
    settle(300).await;
    let screen = pty.screen_text();
    let harness_row = field_row(&screen, "Harness", "Enter pick");
    assert!(
        harness_row.contains("worker"),
        "dropdown pick did not retarget the tier harness: {harness_row:?}\n{screen}"
    );
    assert!(
        screen.contains("unsaved changes"),
        "dirty badge missing after harness pick:\n{screen}"
    );
    pty.write(ENTER)?;
    settle(300).await;
    pty.write(UP)?;
    settle(100).await;
    pty.write(ENTER)?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("unsaved changes"),
        "reselecting the original harness should restore the clean draft:\n{screen}"
    );
    let harness_row = field_row(&screen, "Harness", "Enter pick");
    assert!(
        harness_row.contains("main"),
        "roundtrip did not restore main: {harness_row:?}\n{screen}"
    );

    pty.write(DOWN)?;
    settle(120).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Tier Model", 3).await?;
    wait_screen(&pty, "Alpha Fast", 4).await?;
    pty.write(DOWN)?;
    wait_screen_clear(&pty, &["Probing 'main'", "Loading models"], 6).await?;
    pty.write(ENTER)?;
    settle(400).await;
    assert_screen(&pty, "unsaved changes");
    pty.write(DOWN)?;
    settle(150).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        !effort_row.is_empty() && !effort_row.contains("inherit") && effort_row.contains(" low"),
        "effort row did not adopt the picker effort: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains("inherit"),
        "cyclic inline effort stepping did not move from low to inherit: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains("high"),
        "cyclic inline effort stepping did not move from inherit to high: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains("medium"),
        "cyclic inline effort stepping did not move from high to medium: {effort_row:?}\n{screen}"
    );
    pty.write(LEFT)?;
    settle(100).await;
    let screen = pty.screen_text();
    let effort_row = field_row(&screen, "Effort", "step");
    assert!(
        effort_row.contains(" low") && !effort_row.contains("medium"),
        "cyclic inline effort stepping did not return to low: {effort_row:?}\n{screen}"
    );
    pty.write(TAB)?;
    settle(150).await;
    pty.write(TAB)?;
    settle(150).await;
    for _ in 0..3 {
        pty.write(UP)?;
        settle(80).await;
    }
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(ENTER)?;
    wait_screen(&pty, COMPOSER, 6).await?;
    type_line(&pty, "effort probe").await?;
    wait_screen(&pty, "effort(low)", 8).await?;

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen(&pty, "3 client(s)", 5).await?;
    settle(300).await;
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "● lead", 6).await?;
    wait_screen(&pty, "Switched to lead", 8).await?;
    pty.write(ESC)?;
    settle(300).await;
    pty.write(ESC)?;
    wait_screen(&pty, "lead/", 8).await?;
    exit_success(pty, "tiers inline controls TUI").await?;

    let effort = first_string(
        &world.data_dir,
        "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = 'model-alpha'",
    )
    .await?;
    anyhow::ensure!(
        effort.as_deref() == Some("low"),
        "inline effort was not persisted: {effort:?}"
    );
    let lead = first_string(
        &world.data_dir,
        "SELECT lead_harness_id FROM local_settings LIMIT 1",
    )
    .await?;
    anyhow::ensure!(
        lead.as_deref() == Some("lead"),
        "connect activation did not persist lead harness: {lead:?}"
    );
    let records = std::fs::read_to_string(&records_file).unwrap_or_default();
    let applied_effort = records
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .any(|row| {
            row.get("kind").and_then(serde_json::Value::as_str) == Some("set_config")
                && row.get("config").and_then(serde_json::Value::as_str) == Some("effort")
                && row.get("value").and_then(serde_json::Value::as_str) == Some("low")
        });
    anyhow::ensure!(
        applied_effort,
        "Save & Apply did not send the low effort to the live session; records:\n{records}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn slash_command_aliases() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "seed turn").await?;
    wait_screen(&pty, "echo(model-alpha): seed turn", 8).await?;

    pty.write_str("/")?;
    wait_screen(&pty, "Connect, configure, and authenticate", 5).await?;
    for command in [
        "/connect", "/tiers", "/theme", "/resume", "/new", "/bridge", "/copy", "/fork",
    ] {
        assert!(
            !slash_popup_row(&pty.screen_text(), command).is_empty(),
            "canonical {command} missing from slash popup rows:\n{}",
            pty.screen_text()
        );
    }
    for _ in 0..10 {
        pty.write(DOWN)?;
        settle(60).await;
    }
    for command in ["/export", "/tree", "/help"] {
        assert!(
            !slash_popup_row(&pty.screen_text(), command).is_empty(),
            "canonical {command} missing after scrolling slash popup:\n{}",
            pty.screen_text()
        );
    }
    assert_screen_absent(&pty, "/setup");
    assert_screen_absent(&pty, "/switch");
    assert_screen_absent(&pty, "Alias for");
    assert_screen_absent(&pty, "(alias");
    clear_composer(&pty, 1).await?;
    settle(200).await;

    type_text(&pty, "/fusion").await?;
    wait_screen(&pty, "(alias /fusion)", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    close_overlay_with_esc(&pty, TOPOLOGY).await?;

    type_text(&pty, "/effort").await?;
    wait_screen(&pty, "(alias /effort)", 5).await?;
    clear_composer(&pty, 7).await?;
    settle(200).await;
    type_text(&pty, "/model").await?;
    wait_screen(&pty, "(alias /model)", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    close_overlay_with_esc(&pty, TOPOLOGY).await?;

    type_text(&pty, "/harnesses").await?;
    wait_screen(&pty, "(alias /harnesses)", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Configured", 5).await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    type_text(&pty, "/login").await?;
    wait_screen(&pty, "(alias /login)", 5).await?;
    let screen = pty.screen_text();
    let row = screen
        .lines()
        .find(|line| line.contains("(alias /login)"))
        .unwrap_or_default();
    assert!(
        row.contains("/connect"),
        "/login alias did not resolve to /connect:\n{screen}"
    );
    clear_composer(&pty, 6).await?;
    settle(200).await;

    type_text(&pty, "/rewind").await?;
    wait_screen(&pty, "(alias /rewind)", 5).await?;
    let screen = pty.screen_text();
    let row = screen
        .lines()
        .find(|line| line.contains("(alias /rewind)"))
        .unwrap_or_default();
    assert!(
        row.contains("/tree"),
        "/rewind alias did not resolve to /tree:\n{screen}"
    );
    pty.write(ENTER)?;
    wait_screen(&pty, "Conversation tree", 4).await?;
    close_overlay_with_esc(&pty, "Conversation tree").await?;

    type_text(&pty, "/config").await?;
    settle(500).await;
    assert_screen_absent(&pty, "(alias");
    assert_screen_absent(&pty, "Configure 1/2/3-tier");
    clear_composer(&pty, 7).await?;
    settle(200).await;

    type_text(&pty, "/e").await?;
    wait_screen(&pty, "Export transcript as Markdown", 5).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let export_row = lines
        .iter()
        .position(|line| line.contains("Export transcript as Markdown"))
        .expect("export row");
    let effort_row = lines
        .iter()
        .position(|line| line.contains("(alias /effort)"))
        .unwrap_or(lines.len());
    assert!(
        export_row < effort_row,
        "/e ranked the /effort alias above canonical /export:\n{screen}"
    );
    clear_composer(&pty, 2).await?;
    settle(200).await;

    type_line(&pty, "/help").await?;
    wait_screen(&pty, "Ctrl+C", 5).await?;
    assert_screen(&pty, "/connect");
    assert_screen(&pty, "/tiers");
    assert_screen_absent(&pty, "/setup");
    assert_screen_absent(&pty, "/switch");
    pty.write(ESC)?;
    settle(300).await;
    exit_success(pty, "slash alias TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn conversation_commands() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = conversation_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "turn one").await?;
    wait_screen(&pty, "echo(model-alpha): turn one", 8).await?;
    type_line(&pty, "code sample").await?;
    wait_screen(&pty, "here is code", 8).await?;
    type_line(&pty, "turn three").await?;
    wait_screen(&pty, "echo(model-alpha): turn three", 8).await?;

    type_line(&pty, "/copy").await?;
    wait_screen(&pty, "Copied message", 5).await?;
    type_line(&pty, "/copy code").await?;
    wait_screen(&pty, "Copied code block", 5).await?;
    type_line(&pty, "/copy all").await?;
    wait_screen(&pty, "Copied transcript", 5).await?;

    type_line(&pty, "/export").await?;
    wait_screen(&pty, "Exported transcript", 5).await?;

    type_line(&pty, "/tree").await?;
    wait_screen(&pty, "Conversation tree", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("turn one") || screen.contains("turn 1") || screen.contains("#1"),
        "tree overlay missing turn rows:\n{screen}"
    );
    std::fs::write(world.workspace.join("rewind-marker.txt"), "untouched")?;
    pty.write(b"\x1b[H")?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Forked into session", 6).await?;
    settle(800).await;
    anyhow::ensure!(
        std::fs::read_to_string(world.workspace.join("rewind-marker.txt"))? == "untouched",
        "rewind modified workspace files"
    );
    assert_screen(&pty, "turn one");
    assert_screen_absent(&pty, "turn three");

    type_line(&pty, "branch alpha").await?;
    wait_screen(&pty, "echo(model-alpha): branch alpha", 8).await?;
    settle(300).await;

    type_line(&pty, "/tree").await?;
    wait_screen(&pty, "1 branch", 5).await?;
    assert_screen(&pty, "branch alpha");
    close_overlay_with_esc(&pty, "Conversation tree").await?;

    type_line(&pty, "/fork").await?;
    wait_screen(&pty, "Forked into session", 6).await?;
    settle(800).await;
    assert_screen(&pty, "turn one");
    assert_screen(&pty, "echo(model-alpha): branch alpha");
    exit_success(pty, "conversation commands TUI").await?;

    let mut exports = std::fs::read_dir(&world.workspace)?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("acpc-session-") && name.ends_with(".md"))
        })
        .collect::<Vec<_>>();
    exports.sort();
    anyhow::ensure!(
        !exports.is_empty(),
        "/export wrote no file in {}",
        world.workspace.display()
    );
    let content = std::fs::read_to_string(&exports[0])?;
    anyhow::ensure!(
        content.contains("turn one") && content.contains("echo(model-alpha): turn three"),
        "export content incomplete:\n{}",
        content.chars().take(400).collect::<String>()
    );
    anyhow::ensure!(
        content.contains("print('hello')"),
        "export missing tool/code content:\n{}",
        content.chars().take(400).collect::<String>()
    );

    let lineage = session_lineage(&world.data_dir).await?;
    let forks: Vec<&SessionLineageRow> = lineage
        .iter()
        .filter(|row| row.parent_session_id.is_some())
        .collect();
    anyhow::ensure!(
        forks.len() >= 2,
        "expected at least two forked sessions, got {lineage:?}"
    );
    let roots: Vec<&str> = lineage
        .iter()
        .filter(|row| row.parent_session_id.is_none())
        .map(|row| row.logical_session_id.as_str())
        .collect();
    let rewind_fork = forks[0];
    let head_fork = forks[1];
    let rewind_parent = rewind_fork.parent_session_id.as_deref().unwrap_or_default();
    anyhow::ensure!(
        roots.contains(&rewind_parent),
        "rewind fork parent is not the root session: {lineage:?}"
    );
    anyhow::ensure!(
        head_fork.parent_session_id.as_deref() == Some(rewind_fork.logical_session_id.as_str()),
        "head fork should descend from the rewound session: {lineage:?}"
    );
    anyhow::ensure!(
        rewind_fork.fork_seq.is_some() && head_fork.fork_seq.is_some(),
        "fork rows missing fork_seq linkage: {lineage:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn module05_acceptance() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = module05_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "detail test").await?;
    wait_screen(&pty, "detail done", 8).await?;
    settle(400).await;
    assert_screen_absent(&pty, "detail-output-visible-only-in-full-mode");
    assert_screen_absent(&pty, "thinking deeply about the detail test");
    pty.write(b"\x0f")?;
    wait_screen(&pty, "detail-output-visible-only-in-full-mode", 5).await?;
    assert_screen(&pty, "thinking deeply about the detail test");
    pty.write(b"\x0f")?;
    settle(500).await;
    assert_screen_absent(&pty, "detail-output-visible-only-in-full-mode");

    type_line(&pty, "markdown link").await?;
    wait_screen(&pty, "preserving @ on accept", 8).await?;
    assert_screen_absent(&pty, "file:///");
    assert_screen(&pty, "tmp/plan/01-file.md");
    assert_screen(&pty, "tmp/plan/02-head.md");

    type_line(&pty, "question bare").await?;
    wait_screen(&pty, "Bee question?", 8).await?;
    assert_screen_absent(&pty, "Ay question?");
    assert_screen(&pty, "○");
    assert_screen_absent(&pty, "( )");
    settle(200).await;
    pty.write_str("n")?;
    wait_screen(&pty, "Note", 3).await?;
    pty.write_str("bee note\r")?;
    settle(200).await;
    pty.write_str("1")?;
    wait_screen(&pty, "Ay question?", 4).await?;
    pty.write_str("1")?;
    wait_screen(&pty, "Dee question?", 4).await?;
    pty.write_str("1")?;
    wait_screen(&pty, "Cee question?", 4).await?;
    pty.write_str("1")?;
    wait_screen(&pty, "Review answers", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "bare:b1", 8).await?;
    settle(500).await;
    assert_screen(&pty, "bee note");
    assert_screen(&pty, "Bee question?");

    type_line(&pty, "/resume").await?;
    wait_screen(&pty, "Enter resume", 5).await?;
    wait_screen(&pty, "main ·", 5).await?;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Resumed session", 8).await?;
    settle(500).await;
    assert_screen(&pty, "Bee question?");
    assert_screen(&pty, "bee note");
    exit_success(pty, "module05 acceptance TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
