pub use acpc_e2e::acpc_world::AcpcWorld;
pub use acpc_e2e::db_fixtures::connect;
use acpc_e2e::failure_details::ShownCommand;
pub use acpc_e2e::fake_acp_spec::{
    AttachScript, ElicitStep, FakeControlSpec, FakeModelSpec, FakeOptionSpec, PromptScript,
    Scenario, Step, finish, state, text,
};
pub use acpc_e2e::pty::{PtyOutcome, PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    DOWN, END, ENTER, ESC, HOME, LEFT, RIGHT, TAB, UP, assert_screen, assert_screen_absent,
    clear_composer, close_overlay_with_esc, exit_tui, focus_row_down, open_every_gate, plain_text,
    press_and_wait_for_marked_row, press_and_wait_for_text, press_and_wait_until,
    press_and_wait_until_gone, prove_absent_once_shown, send_and_wait_for_the_end,
    type_into_composer, wait_for_composer_text, wait_for_marked_row, wait_screen,
    wait_screen_clear, wait_until_screen,
};
pub use acpc_e2e::waiting::wait_until;
pub use serde_json::json;
pub use std::collections::BTreeMap;
pub use std::path::{Path, PathBuf};
pub const COLS: u16 = 110;
pub const ROWS: u16 = 32;
pub const COMPOSER: &str = "Type a message · / commands · @ files";
pub const COMPOSER_OFFLINE: &str = "Type a message to start the session";
pub const TIERS_SCREEN: &str = "1-tier";
#[derive(Debug)]
pub struct SessionLineageRow {
    pub logical_session_id: String,
    pub parent_session_id: Option<String>,
    pub fork_seq: Option<i64>,
}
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
pub fn pty_mock_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("pty-session");
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.capabilities.system_prompt = true;
    scenario.controls = mock_controls();
    scenario
}
pub fn echo_prompt_script() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }
}
pub fn generic_echo_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![echo_prompt_script()];
    scenario.repeat_last_prompt = true;
    scenario
}
pub fn spawn_tui(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    spawn_tui_with_rows(world, ROWS)
}
pub fn spawn_tui_with_rows(world: &AcpcWorld, rows: u16) -> anyhow::Result<PtySessionHandle> {
    spawn_sized_tui(world, COLS, rows)
}
pub fn spawn_sized_tui(
    world: &AcpcWorld,
    cols: u16,
    rows: u16,
) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        world.root.path(),
        cols,
        rows,
    )
}
pub fn seed_fake_harness_with_options(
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
    let output = command.shown_output()?;
    anyhow::ensure!(
        output.status.success(),
        "harness add {id} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}
pub fn seed_python_trio(world: &AcpcWorld, scenario: &Scenario) -> anyhow::Result<()> {
    seed_fake_harness_with_options(world, "main", scenario, true, false, None)?;
    seed_fake_harness_with_options(world, "lead", scenario, false, false, None)?;
    seed_fake_harness_with_options(world, "worker", scenario, false, true, None)
}
pub async fn type_line(pty: &PtySessionHandle, value: &str) -> anyhow::Result<()> {
    pty.write_str(value)?;
    pty.write(ENTER)?;
    Ok(())
}
pub async fn exit_success(pty: PtySessionHandle, label: &str) -> anyhow::Result<PtyOutcome> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    anyhow::ensure!(
        outcome.status.success(),
        "{label} exited with {:?}",
        outcome.status
    );
    Ok(outcome)
}
