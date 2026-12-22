mod tui_support;

use std::collections::BTreeMap;
use std::num::NonZero;
use std::path::Path;
use std::time::{Duration, Instant};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::{connect, scalar_count};
use acpc_e2e::fake_acp_spec::{
    FakeControlSpec, FakeModelSpec, FakeOptionSpec, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::pty::{PtyOutcome, PtySession, PtySessionHandle};
use serde_json::json;
use tui_support::{
    DOWN, ENTER, ESC, LEFT, RIGHT, TAB, UP, assert_screen, assert_screen_absent,
    close_overlay_with_esc, exit_tui, mouse_click, mouse_drag, mouse_drag_rows, mouse_move, settle,
    wait_screen, wait_screen_clear,
};
use unicode_width::UnicodeWidthStr;

const COLS: u16 = 110;
const ROWS: u16 = 32;
const COMPOSER: &str = "Type a message · / commands · @ files";
const COMPOSER_OFFLINE: &str = "Type a message to start the session";
const TOPOLOGY: &str = "Topology & Delegation";
const MARKDOWN_REPLY: &str = "# Title\n\n- item with **bold** and `code`\n\n| Name | Count |\n| --- | ---: |\n| alpha | 12 |\n\n```rust\nfn main() {}\n```";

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

fn pty_mock_scenario(log_file: &Path) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("pty-session");
    scenario.log_file = Some(log_file.display().to_string());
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

fn generic_echo_scenario(log_file: &Path) -> Scenario {
    let mut scenario = pty_mock_scenario(log_file);
    scenario.prompts = vec![echo_prompt_script()];
    scenario.repeat_last_prompt = true;
    scenario
}

fn spawn_tui(world: &AcpcWorld, rows: u16) -> anyhow::Result<PtySessionHandle> {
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
        rows,
    )
}

fn seed_trio(world: &AcpcWorld, scenario: &Scenario) {
    world.seed_fake_harness("main", scenario);
    world.seed_fake_harness_as("lead", scenario, false);
    world.seed_fake_harness_as("worker", scenario, false);
}

async fn mark_worker_consumer(data_dir: &Path) -> anyhow::Result<()> {
    let connection = connect(data_dir).await?;
    connection
        .execute(
            "UPDATE harnesses SET consumer_subscription = 1 WHERE harness_id = 'worker'",
            (),
        )
        .await?;
    Ok(())
}

async fn seed_python_trio(world: &AcpcWorld, scenario: &Scenario) -> anyhow::Result<()> {
    seed_trio(world, scenario);
    mark_worker_consumer(&world.data_dir).await
}

async fn first_string(data_dir: &Path, sql: &str) -> anyhow::Result<Option<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next().await? {
        return Ok(Some(row.get::<String>(0)?));
    }
    Ok(None)
}

async fn replace_main_scenario(data_dir: &Path, scenario: &Scenario) -> anyhow::Result<()> {
    let connection = connect(data_dir).await?;
    let changed = connection
        .execute(
            "UPDATE harness_env SET env_value = ? WHERE harness_id = 'main' AND env_key = 'ACPC_FAKE_SCENARIO'",
            [scenario.to_json()],
        )
        .await?;
    anyhow::ensure!(changed == 1, "main fake scenario row missing");
    Ok(())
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

fn screen_row(screen: &str, marker: &str) -> Option<u16> {
    screen
        .lines()
        .position(|line| line.contains(marker))
        .map(|index| index as u16 + 1)
}

async fn wait_main_probe_cycle(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, "Probing 'main'", 4).await?;
    wait_screen_clear(pty, &["Probing 'main'", "Loading models"], 10).await
}

fn display_col(line: &str, marker: &str) -> Option<u16> {
    let byte = line.find(marker)?;
    Some(line[..byte].width() as u16 + 1)
}

fn echo_count(screen: &str) -> usize {
    screen.matches("echo(model-alpha):").count()
}

async fn wait_echo_increase(
    pty: &PtySessionHandle,
    before: usize,
    timeout_secs: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let screen = pty.screen_text();
        if echo_count(&screen) > before {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!("echo did not arrive; screen:\n{screen}");
        }
        settle(50).await;
    }
}

async fn keyboard_stage(
    pty: &PtySessionHandle,
    label: &str,
    keys: &[&[u8]],
    expected: &str,
) -> anyhow::Result<()> {
    let before = echo_count(&pty.screen_text());
    for chunk in keys {
        pty.write(chunk)?;
        settle(150).await;
    }
    pty.write(ENTER)?;
    wait_echo_increase(pty, before, 6).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen
        .lines()
        .filter(|line| line.contains("echo(model-alpha)"))
        .collect();
    let last = lines.last().copied().unwrap_or_default();
    anyhow::ensure!(
        last.contains(expected),
        "{label}: expected {expected:?} in echo {last:?}; screen:\n{screen}"
    );
    Ok(())
}

fn terminal_nonzero(value: u16) -> NonZero<u16> {
    NonZero::new(value.max(1)).expect("terminal dimension")
}

#[tokio::test]
async fn keyboard_effort_theme_mouse() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let records_file = world.workspace.join("config-records.jsonl");
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.records_file = Some(records_file.display().to_string());
    scenario.record_config_options = true;
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("hello a4".into()),
            ack: None,
            steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
        },
        PromptScript {
            expect_text: Some("markdown test".into()),
            ack: None,
            steps: vec![text(MARKDOWN_REPLY), finish()],
        },
    ];
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "hello a4").await?;
    wait_screen(&pty, "echo(model-alpha): hello a4", 8).await?;
    type_line(&pty, "markdown test").await?;
    wait_screen(&pty, "fn main() {}", 8).await?;
    for marker in [
        "Title",
        "• item with bold and code",
        "Name  │ Count",
        "alpha │    12",
        "[copy]",
    ] {
        assert_screen(&pty, marker);
    }

    let echo_row = screen_row(&pty.screen_text(), "echo(model-alpha): hello a4")
        .expect("echo row before transcript drag");
    pty.write(&mouse_drag(4, 24, echo_row))?;
    wait_screen(&pty, "Copied (1 line(s), 20 chars)", 5).await?;

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    settle(500).await;
    pty.write(TAB)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Lead Tier Model", 5).await?;
    pty.write(DOWN)?;
    wait_screen(&pty, "Effort (ACP thought_level): ● Low", 5).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "Effort (ACP thought_level): ● Medium", 3).await?;
    pty.write(LEFT)?;
    wait_screen(&pty, "Effort (ACP thought_level): ● Low", 3).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "unsaved changes", 5).await?;
    assert_screen(&pty, "model-alpha");
    pty.write(TAB)?;
    settle(150).await;
    pty.write(TAB)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, COMPOSER, 8).await?;

    for _ in 0..2 {
        pty.write(b"\x1b.")?;
        settle(150).await;
        pty.write(b"\x1b,")?;
        settle(150).await;
    }
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    pty.write(TAB)?;
    settle(200).await;
    let screen = pty.screen_text();
    let effort_row = screen
        .lines()
        .find(|line| line.contains("Effort") && !line.to_lowercase().contains("model"))
        .unwrap_or_default();
    assert!(
        effort_row.contains(" low")
            && !effort_row.contains("medium")
            && !effort_row.contains("high"),
        "unbound Alt effort shortcuts changed the draft effort row {effort_row:?}; screen:\n{screen}"
    );
    close_overlay_with_esc(&pty, TOPOLOGY).await?;

    for (argument, label) in [
        ("16-color", "16-color"),
        ("high-contrast", "high-contrast"),
        ("dark", "dark"),
        ("light", "light"),
    ] {
        type_line(&pty, &format!("/theme {argument}")).await?;
        wait_screen(&pty, &format!("Theme: {label}"), 4).await?;
    }

    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "● Configured", 5).await?;
    settle(300).await;
    pty.write(RIGHT)?;
    wait_screen(&pty, "● ACP Registry", 4).await?;
    pty.write(LEFT)?;
    wait_screen(&pty, "● Configured", 4).await?;
    close_overlay_with_esc(&pty, "Configured").await?;

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "unsaved changes", 3).await?;
    assert_screen(&pty, "Delegation");
    assert_screen(&pty, "Flexible");
    assert_screen(&pty, "Coordinator");
    pty.write(ESC)?;
    wait_screen(&pty, "Discard unsaved changes?", 3).await?;
    pty.write(ESC)?;
    settle(400).await;
    assert_screen_absent(&pty, "Discard unsaved changes?");
    pty.write(ESC)?;
    wait_screen(&pty, "Discard unsaved changes?", 3).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    settle(400).await;
    assert!(
        !pty.screen_text().contains("\n    Worker"),
        "discarded topology change left the worker tier visible:\n{}",
        pty.screen_text()
    );
    close_overlay_with_esc(&pty, TOPOLOGY).await?;

    pty.write(&mouse_click(COLS - 4, ROWS))?;
    let mut downs = Vec::new();
    for _ in 0..20 {
        downs.extend_from_slice(DOWN);
    }
    pty.write(&downs)?;
    wait_screen(&pty, "Ctrl+C", 5).await?;
    assert_screen_absent(&pty, "Alt+,");
    assert_screen_absent(&pty, "Alt+.");
    assert_screen_absent(&pty, "Ctrl+S");
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 5).await?;
    let first_line = pty
        .screen_text()
        .lines()
        .next()
        .unwrap_or_default()
        .to_owned();
    assert!(
        !first_line.to_lowercase().contains("copy"),
        "copy-mode text visible in status bar: {first_line:?}\n{}",
        pty.screen_text()
    );
    assert_screen_absent(&pty, "copy:on");
    let before_ctrl_s = pty.screen_text();
    pty.write(b"\x13")?;
    settle(500).await;
    assert_eq!(
        pty.screen_text(),
        before_ctrl_s,
        "unbound Ctrl+S changed the rendered screen"
    );

    let outcome = exit_success(pty, "keyboard/theme/mouse TUI").await?;
    let raw = String::from_utf8_lossy(&outcome.output);
    for sequence in ["48;2;20;27;25", "48;2;248;246;239"] {
        assert!(
            raw.contains(sequence),
            "missing exact theme color {sequence} in raw terminal output"
        );
    }
    let loading_at = raw.find("Loading clients").unwrap_or(usize::MAX);
    let configured_at = raw.find("● Configured").unwrap_or(usize::MAX);
    assert!(
        loading_at < usize::MAX && configured_at > loading_at,
        "connect did not render its loading state before the loaded catalog"
    );

    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT theme FROM local_settings WHERE id = 1"
        )
        .await?,
        Some("light".to_owned())
    );
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT model_id FROM tier_model_preferences WHERE tier = 'lead' AND harness_id = 'main'",
        )
        .await?,
        Some("model-alpha".to_owned())
    );
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT thought_level FROM tier_model_effort WHERE tier = 'lead' AND harness_id = 'main' AND model_id = 'model-alpha'",
        )
        .await?,
        Some("low".to_owned())
    );

    let mut reopened_scenario = pty_mock_scenario(&world.fixture_log);
    reopened_scenario.records_file = Some(records_file.display().to_string());
    reopened_scenario.record_config_options = true;
    reopened_scenario.prompts = vec![PromptScript {
        expect_text: Some("effort probe".into()),
        ack: None,
        steps: vec![text("effort(low)"), finish()],
    }];
    replace_main_scenario(&world.data_dir, &reopened_scenario).await?;
    let reopened = spawn_tui(&world, ROWS)?;
    wait_screen(&reopened, "main/model-alpha", 10).await?;
    type_line(&reopened, "effort probe").await?;
    wait_screen(&reopened, "effort(low)", 8).await?;
    assert_screen(&reopened, "main/model-alpha · low");
    let reopen_outcome = exit_success(reopened, "persisted-theme reopen").await?;
    let reopen_raw = String::from_utf8_lossy(&reopen_outcome.output);
    assert!(
        reopen_raw.contains("48;2;248;246;239"),
        "persisted light theme was not active on first repaint"
    );
    let records = std::fs::read_to_string(&records_file).unwrap_or_default();
    let restored_effort = records
        .lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .any(|row| {
            row.get("kind").and_then(serde_json::Value::as_str) == Some("set_config")
                && row.get("config").and_then(serde_json::Value::as_str) == Some("effort")
                && row.get("value").and_then(serde_json::Value::as_str) == Some("low")
        });
    assert!(
        restored_effort,
        "reopened session did not apply the persisted low effort; records:\n{records}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn setup_split_mouse_selection() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "+ Add custom harness", 5).await?;
    wait_screen_clear(&pty, &["Loading clients"], 5).await?;
    let screen = pty.screen_text();
    let lines: Vec<&str> = screen.lines().collect();
    let (_, header) = lines
        .iter()
        .enumerate()
        .find(|(_, line)| {
            line.contains("Configured") && line.contains("ACP Registry") && line.contains("│")
        })
        .map(|(row, line)| (row, *line))
        .expect("connect split header");
    let divider_col = display_col(header, "│").expect("connect divider column");
    let add_row_zero = lines
        .iter()
        .position(|line| line.contains("+ Add custom harness"))
        .expect("add harness row");
    let add_row = add_row_zero as u16 + 1;
    let add_col =
        display_col(lines[add_row_zero], "+ Add custom harness").expect("add harness column");
    let previous = pty.clipboard_decoded().len();
    pty.write(&mouse_drag_rows(
        add_col,
        add_row,
        divider_col + 14,
        add_row + 3,
    ))?;
    let copied = pty.wait_for_clipboard(previous).await?;
    assert!(
        copied.contains("+ Add custom harness") && copied.contains("Sync"),
        "connect split copy missing configured pane rows: {copied:?}\n{}",
        pty.screen_text()
    );
    assert!(
        !copied.contains("Not synced") && !copied.contains("Filter (/)") && !copied.contains("│"),
        "connect split copy leaked the divider or right pane: {copied:?}\n{}",
        pty.screen_text()
    );
    exit_success(pty, "connect split selection TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn setup_model_picker_per_model_effort() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    settle(600).await;
    pty.write(TAB)?;
    settle(150).await;
    pty.write(TAB)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Default Model for 'main'", 5).await?;
    wait_screen(&pty, "Beta Deep", 10).await?;
    assert_screen(&pty, "Alpha Fast");
    assert_screen(&pty, "Beta Deep");
    assert_screen(&pty, "Orchestrator");
    pty.write(DOWN)?;
    settle(300).await;
    pty.write(DOWN)?;
    wait_main_probe_cycle(&pty).await?;
    wait_screen(&pty, "Effort (ACP thought_level): ● Medium", 5).await?;
    for _ in 0..2 {
        pty.write(RIGHT)?;
        settle(80).await;
    }
    wait_screen(&pty, "Effort (ACP thought_level): ● Xhigh", 3).await?;
    pty.write(DOWN)?;
    wait_main_probe_cycle(&pty).await?;
    wait_screen(&pty, "Effort not supported", 4).await?;
    pty.write(UP)?;
    wait_screen(&pty, "Effort (ACP thought_level): ● Xhigh", 3).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "unsaved changes", 5).await?;
    pty.write(TAB)?;
    settle(150).await;
    pty.write(ENTER)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    exit_success(pty, "tiers model picker TUI").await?;

    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT default_model FROM harnesses WHERE harness_id = 'main'",
        )
        .await?,
        Some("model-beta".to_owned())
    );
    assert_eq!(
        first_string(
            &world.data_dir,
            "SELECT thought_level FROM harness_model_effort WHERE harness_id = 'main' AND model_id = 'model-beta'",
        )
        .await?,
        Some("xhigh".to_owned())
    );
    assert_eq!(
        scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM harness_model_effort_options WHERE harness_id = 'main' AND model_id = 'model-beta'",
        )
        .await?,
        4
    );
    assert_eq!(
        scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM harness_model_effort_probes WHERE harness_id = 'main' AND model_id = 'model-orchestrator'",
        )
        .await?,
        1
    );
    assert_eq!(
        scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM harness_model_effort_options WHERE harness_id = 'main' AND model_id = 'model-orchestrator'",
        )
        .await?,
        0
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn scroll_anchoring() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    let mut steps = Vec::new();
    for index in 0..48 {
        steps.push(Step::Update {
            update: json!({
                "sessionUpdate": "agent_message_chunk",
                "content": {"type": "text", "text": format!("stream-line-{index:03}\n")},
            }),
        });
        steps.push(Step::Delay { ms: 25 });
    }
    steps.push(text("stream end"));
    steps.push(finish());
    scenario.prompts = vec![PromptScript {
        expect_text: Some("stream test".into()),
        ack: None,
        steps,
    }];
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "stream test").await?;
    wait_screen(&pty, "stream-line-012", 4).await?;
    pty.write(b"\x1b[5~")?;
    settle(150).await;
    let before =
        screen_row(&pty.screen_text(), "stream-line-012").expect("anchor line after scrolling up");
    settle(550).await;
    let after = screen_row(&pty.screen_text(), "stream-line-012");
    assert_eq!(
        after,
        Some(before),
        "streaming dragged the viewport while scrolled up: before row {before}, after row {after:?}\n{}",
        pty.screen_text()
    );
    assert_screen(&pty, "new");
    assert_screen(&pty, "↓");
    pty.write(b"\x1b[F")?;
    wait_screen(&pty, "stream end", 4).await?;
    settle(350).await;
    assert!(
        screen_row(&pty.screen_text(), "stream end").is_some(),
        "stream end missing after jumping to bottom:\n{}",
        pty.screen_text()
    );
    assert_screen_absent(&pty, "↓");
    let final_screen = pty.screen_text();
    exit_success(pty, "scroll anchoring TUI").await?;
    assert!(
        final_screen.contains("stream end"),
        "stream output missing:\n{final_screen}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn hover_highlight() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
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
    }];
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "detail test").await?;
    wait_screen(&pty, "detail done", 8).await?;
    settle(300).await;
    let row_zero = pty
        .screen_text()
        .lines()
        .position(|line| line.contains("▸ Thinking"))
        .expect("thinking fold row before hover");
    pty.write(&mouse_move(12, row_zero as u16 + 1))?;
    settle(350).await;

    let capture = pty.captured_output();
    let mut parser = vt100::Parser::new(terminal_nonzero(ROWS), terminal_nonzero(COLS), 0);
    parser.process(&capture);
    let screen = parser.screen();
    let contents = screen.contents();
    let lines: Vec<&str> = contents.lines().collect();
    let line = lines.get(row_zero).copied().unwrap_or_default();
    let chars: Vec<char> = line.chars().collect();
    let content_width = chars.len().saturating_sub(1).max(1);
    let visible: Vec<usize> = chars
        .iter()
        .take(content_width)
        .enumerate()
        .filter_map(|(index, ch)| (!ch.is_whitespace()).then_some(index))
        .collect();
    assert!(
        !visible.is_empty(),
        "thinking fold row became blank after hover: {line:?}\n{contents}"
    );
    let first = visible[0];
    let last = visible[visible.len() - 1];
    let expected = vt100::Color::Idx(238);
    let mut missing = Vec::new();
    for col in first..=last {
        let bg = screen
            .cell(row_zero as u16, col as u16)
            .map(|cell| cell.bgcolor());
        if bg != Some(expected) {
            missing.push((col, bg));
        }
    }
    assert!(
        missing.is_empty(),
        "hover highlight is chopped or missing inside columns {first}..={last}: {:?}\n{line:?}\n{contents}",
        missing.iter().take(12).collect::<Vec<_>>()
    );
    for col in (last + 1)..content_width {
        let bg = screen
            .cell(row_zero as u16, col as u16)
            .map(|cell| cell.bgcolor());
        assert_ne!(
            bg,
            Some(expected),
            "hover highlight spilled past the end of the content span at column {last}: {line:?}"
        );
    }

    let final_screen = pty.screen_text();
    exit_success(pty, "hover highlight TUI").await?;
    assert!(
        final_screen.contains("detail done"),
        "detail output missing:\n{final_screen}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn composer_keyboard_parity() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let pty = spawn_tui(&world, 80)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    let stages: [(&str, Vec<&[u8]>, &str); 12] = [
        (
            "ctrl+backspace word",
            vec![b"aa bb", b"\x1b[127;5u", b"cc"],
            "echo(model-alpha): aa cc",
        ),
        (
            "ctrl+backspace punctuation run",
            vec![b"ab--cd", b"\x1b[127;5u", b"\x1b[127;5u", b"X"],
            "echo(model-alpha): abX",
        ),
        (
            "ctrl+left",
            vec![b"red blue", b"\x1b[1;5D", b"X"],
            "echo(model-alpha): red Xblue",
        ),
        (
            "ctrl+right",
            vec![b"red blue", b"\x1b[H", b"\x1b[1;5C", b"X"],
            "echo(model-alpha): red Xblue",
        ),
        (
            "alt+left",
            vec![b"go far", b"\x1b[1;3D", b"X"],
            "echo(model-alpha): go Xfar",
        ),
        (
            "alt+right",
            vec![b"go far", b"\x1b[H", b"\x1b[1;3C", b"X"],
            "echo(model-alpha): go Xfar",
        ),
        (
            "ctrl+delete",
            vec![b"big dog", b"\x1b[H", b"\x1b[3;5~"],
            "echo(model-alpha): dog",
        ),
        (
            "alt+backspace",
            vec![b"aa bb", b"\x1b\x7f", b"cc"],
            "echo(model-alpha): aa cc",
        ),
        (
            "alt+delete",
            vec![b"big dog", b"\x1b[H", b"\x1b[3;3~"],
            "echo(model-alpha): dog",
        ),
        (
            "home end",
            vec![b"mid", b"\x1b[H", b"X", b"\x1b[F", b"Y"],
            "echo(model-alpha): XmidY",
        ),
        (
            "undo redo",
            vec![b"abc", b"\x1a", b"\x1a", b"\x19"],
            "echo(model-alpha): ab",
        ),
        (
            "ctrl+u is unbound",
            vec![b"keep", b"\x15"],
            "echo(model-alpha): keep",
        ),
    ];
    let mut completed = 0usize;
    for (label, keys, expected) in &stages {
        keyboard_stage(&pty, label, keys, expected).await?;
        completed += 1;
    }

    let before = echo_count(&pty.screen_text());
    for chunk in [
        &b"l1"[..],
        b"\x1b\r",
        b"l2",
        b"\x1b[1;5H",
        b"S",
        b"\x1b[1;5F",
        b"E",
    ] {
        pty.write(chunk)?;
        settle(150).await;
    }
    pty.write(ENTER)?;
    wait_echo_increase(&pty, before, 6).await?;
    assert_screen(&pty, "Sl1");
    assert_screen(&pty, "l2E");

    let before = echo_count(&pty.screen_text());
    for chunk in [&b"k1"[..], b"\x1b\r", b"k2", b"\x1b[H", b"X"] {
        pty.write(chunk)?;
        settle(150).await;
    }
    pty.write(ENTER)?;
    wait_echo_increase(&pty, before, 6).await?;
    assert_screen(&pty, "Xk2");

    type_line(&pty, "/resume").await?;
    wait_screen(&pty, "Enter resume", 5).await?;
    pty.write_str("alpha beta")?;
    settle(300).await;
    pty.write(b"\x1b[127;5u")?;
    settle(300).await;
    pty.write_str("gamma")?;
    settle(300).await;
    assert_screen(&pty, "alpha gamma");
    pty.write(ESC)?;
    settle(300).await;

    exit_success(pty, "keyboard parity TUI").await?;
    assert_eq!(completed, 12, "not all echo stages completed");
    world.assert_clean_fixture();
    Ok(())
}
