pub use acpc_e2e::acpc_world::AcpcWorld;
pub use acpc_e2e::fake_acp_spec::{
    AttachScript, ElicitStep, FakeControlSpec, FakeModelSpec, FakeOptionSpec, PermissionStep,
    PromptScript, Scenario, Step, finish, text,
};
pub use acpc_e2e::interactive::wait_for_file;
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    CTRL_C, DOWN, ENTER, ESC, LEFT, RIGHT, SHIFT_TAB, TAB, UP, assert_screen, clear_composer,
    click_right_of, click_text, close_overlay_with_esc, exit_tui, hold_key_until_seen_repeatedly,
    plain_text, press_and_wait_for_text, press_and_wait_until, press_and_wait_until_gone,
    send_and_wait_for_the_end, type_into_composer, wait_for_composer_text, wait_for_marked_row,
    wait_screen, wait_screen_clear, wait_until_screen,
};
pub use acpc_e2e::waiting::{wait_until, wait_until_early_answers_count};
pub use serde_json::{Value, json};
pub use std::collections::BTreeMap;
pub use std::path::Path;
pub const COLS: u16 = 110;
pub const ROWS: u16 = 32;
pub const COMPOSER: &str = "Type a message · / commands · @ files";
pub const COMPOSER_BEFORE_A_SESSION: &str = "Type a message";
#[derive(Clone, Copy)]
pub enum SteerTransport {
    Native,
    PromptsV2,
    PromptsV1,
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
        available_commands: vec![json!({"name": "research", "description": "Deep research run"})],
        ..FakeControlSpec::default()
    }
}
pub fn versioned_scenario(world: &AcpcWorld, base: Scenario) -> Scenario {
    let mut scenario = base.named("pty-mock").session("sess-single");
    scenario.emit_session_new_idle = false;
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.pid_file = Some(world.pid_file.display().to_string());
    scenario.controls = mock_controls();
    scenario
}
pub fn base_scenario(world: &AcpcWorld) -> Scenario {
    versioned_scenario(world, Scenario::v2())
}
pub fn echo_script() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }
}
pub fn spawn_tui(
    world: &AcpcWorld,
    extra_args: &[&str],
    rows: u16,
) -> anyhow::Result<PtySessionHandle> {
    spawn_sized_tui(world, extra_args, COLS, rows)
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
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &args,
        &[],
        &world.workspace,
        cols,
        rows,
    )
}
pub async fn session_event_rows(data_dir: &Path) -> anyhow::Result<Vec<(String, Value)>> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let rows = connection
        .query("SELECT kind, payload FROM session_events ORDER BY seq", ())
        .await?;
    let mut events = Vec::new();
    for row in rows {
        let kind = row.get::<String>(0)?;
        let payload = row.get::<String>(1)?;
        let parsed = serde_json::from_str(&payload)?;
        events.push((kind, parsed));
    }
    Ok(events)
}
pub fn submitted_rows(events: &[(String, Value)]) -> Vec<&Value> {
    events
        .iter()
        .filter(|(kind, _)| kind == "prompt_submitted")
        .map(|(_, payload)| payload)
        .collect()
}
pub fn multi_question_schema() -> Value {
    json!({
        "type": "object",
        "required": ["question_1", "question_2"],
        "properties": {
            "question_1": {
                "type": "string",
                "title": "Which storage engine?",
                "oneOf": [
                    {"const": "sqlite", "title": "SQLite", "description": "Embedded file database"},
                    {"const": "postgres", "title": "PostgreSQL", "description": "Client-server SQL"},
                ],
            },
            "question_1_other": {
                "type": "string",
                "title": "Other storage",
            },
            "question_1_note": {
                "type": "string",
                "title": "Note for storage",
            },
            "question_2": {
                "type": "array",
                "title": "Target platforms?",
                "items": {
                    "anyOf": [
                        {"const": "linux", "title": "Linux"},
                        {"const": "macos", "title": "macOS"},
                        {"const": "windows", "title": "Windows"},
                    ]
                },
            },
            "question_2_note": {
                "type": "string",
                "title": "Note for platforms",
            },
        },
    })
}
pub fn elicit_step(
    id: &str,
    message: &str,
    schema: Value,
    expect_action: &str,
    expect_content: Option<Value>,
) -> Step {
    Step::Elicit(ElicitStep {
        id: id.into(),
        mode: "form".into(),
        message: message.into(),
        requested_schema: Some(schema),
        expect_action: Some(expect_action.into()),
        expect_content,
        ..ElicitStep::default()
    })
}
