pub use acpc_e2e::acpc_world::AcpcWorld;
pub use acpc_e2e::db_fixtures::{connect, scalar_count};
pub use acpc_e2e::fake_acp_spec::{
    FakeControlSpec, FakeModelSpec, FakeOptionSpec, PromptScript, Scenario, Step, finish, text,
};
pub use acpc_e2e::pty::{PtyOutcome, PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    CTRL_C, DOWN, ENTER, ESC, LEFT, RIGHT, TAB, UP, assert_screen, assert_screen_absent,
    clear_composer, close_overlay_with_esc, exit_tui, focus_row_down, mouse_click, mouse_drag,
    mouse_drag_rows, mouse_move, press_and_wait_for_text, press_and_wait_until,
    press_and_wait_until_gone, prove_absent_once_shown, send_and_wait_for_the_end, settle,
    type_into_composer, wait_for_marked_row, wait_screen, wait_screen_clear, wait_until_screen,
};
pub use serde_json::json;
pub use std::collections::BTreeMap;
pub use std::num::NonZero;
pub use std::path::Path;
pub use std::time::{Duration, Instant};
pub use unicode_width::UnicodeWidthStr;
pub const COLS: u16 = 110;
pub const ROWS: u16 = 32;
pub const COMPOSER: &str = "Type a message · / commands · @ files";
pub const COMPOSER_OFFLINE: &str = "Type a message to start the session";
pub const TIERS_SCREEN: &str = "1-tier";
pub const MARKDOWN_REPLY: &str = "# Title\n\n- item with **bold** and `code`\n\n| Name | Count |\n| --- | ---: |\n| alpha | 12 |\n\n```rust\nfn main() {}\n```";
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
pub fn pty_mock_scenario(log_file: &Path) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("pty-session");
    scenario.log_file = Some(log_file.display().to_string());
    scenario.controls = mock_controls();
    scenario
}
pub fn spawn_tui(world: &AcpcWorld, rows: u16) -> anyhow::Result<PtySessionHandle> {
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
pub fn seed_trio(world: &AcpcWorld, scenario: &Scenario) {
    world.seed_fake_harness("main", scenario);
    world.seed_fake_harness_as("lead", scenario, false);
    world.seed_fake_harness_as("worker", scenario, false);
}
pub async fn mark_worker_consumer(data_dir: &Path) -> anyhow::Result<()> {
    let connection = connect(data_dir).await?;
    connection
        .execute(
            "UPDATE harnesses SET consumer_subscription = 1 WHERE harness_id = 'worker'",
            (),
        )
        .await?;
    Ok(())
}
pub async fn seed_python_trio(world: &AcpcWorld, scenario: &Scenario) -> anyhow::Result<()> {
    seed_trio(world, scenario);
    mark_worker_consumer(&world.data_dir).await
}
pub async fn first_string(data_dir: &Path, sql: &str) -> anyhow::Result<Option<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next() {
        return Ok(Some(row.get::<String>(0)?));
    }
    Ok(None)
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
pub fn screen_row(screen: &str, marker: &str) -> Option<u16> {
    screen
        .lines()
        .position(|line| line.contains(marker))
        .map(|index| index as u16 + 1)
}
