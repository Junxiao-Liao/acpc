mod tui_support;

use std::collections::BTreeMap;
use std::path::Path;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    AttachScript, ElicitStep, FakeControlSpec, FakeModelSpec, FakeOptionSpec, PermissionStep,
    PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use serde_json::{Value, json};
use tui_support::{DOWN, RIGHT, SHIFT_TAB, TAB, exit_tui, plain_text, settle, wait_screen};

const COLS: u16 = 110;
const ROWS: u16 = 32;
const COMPOSER: &str = "Type a message · / commands · @ files";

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
        available_commands: vec![json!({"name": "research", "description": "Deep research run"})],
        ..FakeControlSpec::default()
    }
}

fn versioned_scenario(world: &AcpcWorld, base: Scenario) -> Scenario {
    let mut scenario = base.named("pty-mock").session("sess-single");
    scenario.emit_session_new_idle = false;
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.pid_file = Some(world.pid_file.display().to_string());
    scenario.controls = mock_controls();
    scenario
}

fn base_scenario(world: &AcpcWorld) -> Scenario {
    versioned_scenario(world, Scenario::v2())
}

fn echo_script() -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }
}

fn spawn_tui(
    world: &AcpcWorld,
    extra_args: &[&str],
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
        COLS,
        rows,
    )
}

fn flat_screen(pty: &PtySessionHandle) -> String {
    pty.screen_text()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

async fn session_event_rows(data_dir: &Path) -> anyhow::Result<Vec<(String, Value)>> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query("SELECT kind, payload FROM session_events ORDER BY seq", ())
        .await?;
    let mut events = Vec::new();
    while let Some(row) = rows.next().await? {
        let kind = row.get::<String>(0)?;
        let payload = row.get::<String>(1)?;
        let parsed = serde_json::from_str(&payload)?;
        events.push((kind, parsed));
    }
    Ok(events)
}

fn submitted_rows(events: &[(String, Value)]) -> Vec<&Value> {
    events
        .iter()
        .filter(|(kind, _)| kind == "prompt_submitted")
        .map(|(_, payload)| payload)
        .collect()
}

fn structured_form_schema() -> Value {
    json!({
        "type": "object",
        "required": ["a_text", "b_number", "c_bool", "d_enum"],
        "properties": {
            "a_text": {"type": "string", "title": "Service", "minLength": 3},
            "b_number": {"type": "integer", "title": "Replicas", "minimum": 1, "maximum": 5, "default": 2},
            "c_bool": {"type": "boolean", "title": "Enabled", "default": true},
            "d_enum": {
                "type": "string",
                "title": "Tier",
                "default": "small",
                "oneOf": [
                    {"const": "small", "title": "Small"},
                    {"const": "large", "title": "Large"},
                ],
            },
        },
    })
}

fn single_question_schema() -> Value {
    json!({
        "type": "object",
        "required": ["question_1"],
        "properties": {
            "question_1": {
                "type": "string",
                "title": "Pick the only option?",
                "oneOf": [
                    {"const": "alpha", "title": "Alpha"},
                    {"const": "beta", "title": "Beta"},
                ],
            },
            "question_1_note": {
                "type": "string",
                "title": "Note for only option",
            },
        },
    })
}

fn multi_question_schema() -> Value {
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

fn elicit_step(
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

#[derive(Clone, Copy)]
enum SteerTransport {
    Native,
    PromptsV2,
    PromptsV1,
}

fn steering_variant_scenario(
    world: &AcpcWorld,
    marker: &Path,
    variant: SteerTransport,
) -> Scenario {
    let mut scenario = match variant {
        SteerTransport::PromptsV1 => versioned_scenario(world, Scenario::v1()),
        _ => base_scenario(world),
    };
    scenario.attach = Some(AttachScript {
        expect_session_id: Some("sess-single".into()),
        steps: vec![
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            finish(),
        ],
        ..AttachScript::default()
    });
    let dispatched = Step::WriteFile {
        path: marker.display().to_string(),
        content: "dispatched".into(),
    };
    match variant {
        SteerTransport::Native => {
            scenario.capabilities.mid_turn_steer = true;
            scenario.steer.accept = true;
            scenario.prompts = vec![
                PromptScript {
                    expect_text: Some("slow steer".into()),
                    ack: None,
                    steps: vec![
                        dispatched,
                        Step::WaitSteer { count: Some(1) },
                        Step::Delay { ms: 1500 },
                        text("steer-echo:mid correction"),
                        finish(),
                    ],
                },
                echo_script(),
            ];
        }
        _ => {
            scenario.capabilities.mid_turn_prompts = true;
            let gate = world.path("steer-prompt-gate");
            scenario.prompts = vec![
                PromptScript {
                    expect_text: Some("slow steer".into()),
                    ack: None,
                    steps: vec![
                        dispatched,
                        Step::WaitFile {
                            path: gate.display().to_string(),
                            timeout_ms: None,
                        },
                        text("steer-echo:mid correction"),
                        finish(),
                    ],
                },
                PromptScript {
                    expect_text: Some("mid correction".into()),
                    ack: None,
                    steps: vec![Step::WriteFile {
                        path: gate.display().to_string(),
                        content: "steered".into(),
                    }],
                },
                echo_script(),
            ];
        }
    }
    scenario.repeat_last_prompt = true;
    scenario
}

#[tokio::test]
async fn structured_form() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = base_scenario(&world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("form test".into()),
        ack: None,
        steps: vec![
            elicit_step(
                "pty-form",
                "Deployment details",
                structured_form_schema(),
                "accept",
                Some(json!({"a_text": "abc", "b_number": 2, "c_bool": false, "d_enum": "large"})),
            ),
            text("form:abc:2:false:large"),
            finish(),
        ],
    }];
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("form test\r")?;
    wait_screen(&pty, "ACP v2 Structured Form", 8).await?;
    pty.write(b"\x06")?;
    wait_screen(&pty, "[form 1]", 5).await?;
    pty.write(b"\x06")?;
    wait_screen(&pty, "ACP v2 Structured Form", 5).await?;
    let screen = pty.screen_text();
    for needle in ["Service*", "Replicas*", "Enabled*", "Tier*"] {
        assert!(
            screen.contains(needle),
            "typed form field {needle} missing:\n{screen}"
        );
    }
    for needle in ["2", "[x] true", "‹ Small ›"] {
        assert!(
            screen.contains(needle),
            "schema default {needle} missing:\n{screen}"
        );
    }
    pty.write_str("\r")?;
    wait_screen(&pty, "Field 'Service' is required.", 5).await?;
    pty.write_str("ab")?;
    settle(100).await;
    pty.write_str("\r")?;
    wait_screen(
        &pty,
        "That answer does not match the requested form; the form is still open.",
        5,
    )
    .await?;
    pty.write_str("c")?;
    settle(80).await;
    pty.write(DOWN)?;
    settle(80).await;
    pty.write(DOWN)?;
    settle(80).await;
    pty.write_str(" ")?;
    settle(80).await;
    pty.write(DOWN)?;
    settle(80).await;
    pty.write(RIGHT)?;
    settle(80).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("[ ] false") && screen.contains("‹ Large ›"),
        "boolean/enum controls did not update:\n{screen}"
    );
    pty.write_str("\r")?;
    wait_screen(&pty, "form:abc:2:false:large", 6).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "structured form TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("form:abc:2:false:large"),
        "accepted form answer missing from output"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn interactive_ux_upgrades() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir_all(world.workspace.join("src"))?;
    std::fs::write(
        world.workspace.join("src").join("main.rs"),
        "fn main() {}\n",
    )?;
    std::fs::write(world.workspace.join("README.md"), "seed\n")?;
    let mut scenario = base_scenario(&world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("alpha mid beta".into()),
            ack: None,
            steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
        },
        PromptScript {
            expect_text: Some("approval keep".into()),
            ack: None,
            steps: vec![
                Step::Permission(PermissionStep {
                    id: "pty-permission".into(),
                    title: "live approval survives paging".into(),
                    expect_outcome: Some("selected".into()),
                    ..PermissionStep::default()
                }),
                text("approval done"),
                finish(),
            ],
        },
        echo_script(),
        PromptScript {
            expect_text: Some("question test".into()),
            ack: None,
            steps: vec![
                elicit_step(
                    "pty-question",
                    "Architecture decisions",
                    multi_question_schema(),
                    "accept",
                    Some(json!({
                        "question_1": "postgres",
                        "question_1_note": "fast path",
                        "question_2": ["linux", "macos"],
                    })),
                ),
                text("q:postgres:fast path:linux,macos"),
                finish(),
            ],
        },
    ];
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("alpha beta")?;
    settle(80).await;
    pty.write(b"\x1b[1;5D")?;
    settle(80).await;
    pty.write_str("mid \r")?;
    wait_screen(&pty, "echo(model-alpha): alpha mid beta", 6).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("main/model-alpha"),
        "harness/model attribution missing:\n{screen}"
    );

    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Allow Edits", 5).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Auto", 5).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Bypass", 5).await?;
    pty.write_str("approval keep\r")?;
    wait_screen(&pty, "approval done", 6).await?;

    pty.write_str("@READ")?;
    wait_screen(&pty, "README.md", 4).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains(" Files "),
        "file completion popup missing:\n{screen}"
    );
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(TAB)?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("@README.md"),
        "accept did not insert the completed path:\n{screen}"
    );
    for _ in 0..11 {
        pty.write(b"\x7f")?;
        settle(20).await;
    }
    settle(200).await;

    pty.write_str("/th")?;
    wait_screen(&pty, "Switch terminal color theme", 5).await?;
    pty.write(TAB)?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("/theme"),
        "Tab did not complete the slash command:\n{screen}"
    );
    for _ in 0..8 {
        pty.write(b"\x7f")?;
        settle(30).await;
    }

    let pasted = (0..30)
        .map(|index| format!("line {index}"))
        .collect::<Vec<_>>()
        .join("\n");
    pty.write_str(&format!("\x1b[200~{pasted}\x1b[201~"))?;
    settle(500).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("[Pasted #1 · 30 lines]"),
        "large paste did not collapse into a chip:\n{screen}"
    );
    pty.write_str(" chip probe\r")?;
    wait_screen(&pty, "line 5", 5).await?;

    pty.write_str("question test\r")?;
    wait_screen(&pty, "Which storage engine?", 6).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("SQLite") && screen.contains("Embedded file database"),
        "question options or descriptions missing:\n{screen}"
    );
    settle(300).await;
    pty.write_str("n")?;
    settle(80).await;
    pty.write_str("fast path\r")?;
    settle(100).await;
    pty.write_str("2")?;
    wait_screen(&pty, "Target platforms?", 5).await?;
    pty.write_str("1")?;
    settle(80).await;
    pty.write_str("2")?;
    settle(80).await;
    pty.write(TAB)?;
    wait_screen(&pty, "Review answers", 5).await?;
    pty.write_str("\r")?;
    wait_screen(&pty, "q:postgres:fast path:linux,macos", 6).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "interactive UX upgrades TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("q:postgres:fast path:linux,macos"),
        "question submission missing from output"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn question_form_acceptance() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = base_scenario(&world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("question one".into()),
            ack: None,
            steps: vec![
                elicit_step(
                    "pty-question-one",
                    "Single decision",
                    single_question_schema(),
                    "accept",
                    Some(json!({"question_1": "alpha"})),
                ),
                text("one:alpha"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("question test".into()),
            ack: None,
            steps: vec![
                elicit_step(
                    "pty-question",
                    "Architecture decisions",
                    multi_question_schema(),
                    "accept",
                    Some(json!({
                        "question_1_other": "custom storage",
                        "question_1_note": "storage note",
                        "question_2": ["linux", "macos"],
                        "question_2_note": "platform note",
                    })),
                ),
                text("q:custom storage:storage note:linux,macos:platform note"),
                finish(),
            ],
        },
        PromptScript {
            expect_text: Some("question test".into()),
            ack: None,
            steps: vec![
                elicit_step(
                    "pty-question-again",
                    "Architecture decisions",
                    multi_question_schema(),
                    "cancel",
                    None,
                ),
                finish(),
            ],
        },
    ];
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;

    pty.write_str("question one\r")?;
    wait_screen(&pty, "Pick the only option?", 6).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("Single choice"),
        "single-choice badge missing:\n{screen}"
    );
    assert!(
        screen.contains("○"),
        "single-choice radio glyphs missing:\n{screen}"
    );
    assert!(
        !screen.contains("[ ] Q1") && !screen.contains("✓ Submit"),
        "single-question form still shows redundant tabs:\n{screen}"
    );
    settle(300).await;
    pty.write_str("\r")?;
    wait_screen(&pty, "one:alpha", 6).await?;

    pty.write_str("question test\r")?;
    wait_screen(&pty, "Which storage engine?", 6).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("Single choice"),
        "single-choice badge missing:\n{screen}"
    );
    assert!(screen.contains("○"), "radio glyphs missing:\n{screen}");
    assert!(
        screen.contains("1-9/Enter select"),
        "single-choice footer missing:\n{screen}"
    );
    pty.write_str("n")?;
    pty.write_str("storage note")?;
    pty.write_str("\r")?;
    settle(100).await;
    pty.write_str("3")?;
    wait_screen(&pty, "type custom answer", 5).await?;
    wait_screen(&pty, "Esc back to options", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("Which storage engine?"),
        "question title scrolled away while editing Other:\n{screen}"
    );
    assert!(
        screen.contains("Esc back to options"),
        "Other footer missing:\n{screen}"
    );
    pty.write_str("custom storage")?;
    pty.write(b"\x1b")?;
    settle(120).await;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("Cancel questions?"),
        "Esc inside Other opened cancel confirmation instead of leaving edit mode:\n{screen}"
    );
    pty.write_str("\r")?;
    settle(80).await;
    pty.write_str("\r")?;
    wait_screen(&pty, "Target platforms?", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("Multiple choice"),
        "multi-choice badge missing:\n{screen}"
    );
    assert!(
        screen.contains("☐"),
        "multi-choice checkbox glyphs missing:\n{screen}"
    );
    assert!(
        screen.contains("Space/1-9 toggle"),
        "multi-choice footer missing:\n{screen}"
    );
    pty.write_str("1")?;
    settle(60).await;
    pty.write_str("2")?;
    settle(60).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("☑"),
        "checked multi-choice glyph missing:\n{screen}"
    );
    pty.write_str("n")?;
    pty.write_str("platform note")?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("Target platforms?"),
        "question title scrolled away while editing a note:\n{screen}"
    );
    pty.write_str("\r")?;
    settle(80).await;
    pty.write(TAB)?;
    wait_screen(&pty, "Review answers", 5).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("custom storage"),
        "custom Other missing from review:\n{screen}"
    );
    settle(300).await;
    pty.write_str("\r")?;
    wait_screen(
        &pty,
        "q:custom storage:storage note:linux,macos:platform note",
        6,
    )
    .await?;
    let flat = flat_screen(&pty);
    assert!(
        flat.contains("Which storage engine?: custom storage"),
        "custom Other summary did not use the parent question title:\n{}",
        pty.screen_text()
    );
    assert!(
        flat.contains("note: storage note"),
        "question note missing from summary:\n{}",
        pty.screen_text()
    );
    assert!(
        !flat.contains("Other: custom storage"),
        "custom Other summary used the companion field title:\n{}",
        pty.screen_text()
    );

    pty.write_str("question test\r")?;
    wait_screen(&pty, "Single choice", 6).await?;
    pty.write(b"\x1b")?;
    wait_screen(&pty, "Cancel questions?", 5).await?;
    pty.write(b"\x1b")?;
    settle(120).await;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("Cancel questions?"),
        "Esc did not dismiss cancel confirmation:\n{screen}"
    );
    assert!(
        screen.contains("Single choice"),
        "form closed instead of resuming edit:\n{screen}"
    );
    pty.write(b"\x1b")?;
    wait_screen(&pty, "Cancel questions?", 5).await?;
    pty.write_str("n")?;
    settle(120).await;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("Cancel questions?"),
        "N did not dismiss cancel confirmation:\n{screen}"
    );
    assert!(
        screen.contains("Single choice"),
        "N closed the form:\n{screen}"
    );
    pty.write(b"\x1b")?;
    wait_screen(&pty, "Cancel questions?", 5).await?;
    pty.write_str("\r")?;
    wait_screen(&pty, "Form cancelled", 4).await?;
    settle(1000).await;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("Single choice"),
        "cancelled form re-opened while resolution was in flight:\n{screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "question form acceptance TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("q:custom storage:storage note:linux,macos:platform note"),
        "custom question submission missing from output"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn mid_turn_steering() -> anyhow::Result<()> {
    for variant in [
        SteerTransport::Native,
        SteerTransport::PromptsV2,
        SteerTransport::PromptsV1,
    ] {
        run_mid_turn_steering(variant).await?;
    }
    Ok(())
}

async fn run_mid_turn_steering(variant: SteerTransport) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("steer-turn-active");
    let scenario = steering_variant_scenario(&world, &marker, variant);
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], 80)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("slow steer\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("mid correction\r")?;
    wait_screen(&pty, "mid correction", 2).await?;
    wait_screen(&pty, "steer-echo:mid correction", 6).await?;
    for index in 0..11 {
        let prompt = format!("replay filler {index}");
        pty.write_str(&format!("{prompt}\r"))?;
        wait_screen(&pty, &format!("echo(model-alpha): {prompt}"), 3).await?;
    }
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "Enter resume", 5).await?;
    settle(300).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write_str("\r")?;
    settle(1200).await;
    pty.write(b"\x1b[H")?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("slow steer") && screen.contains("mid correction"),
        "native steering turn incomplete after resume replay:\n{screen}"
    );
    assert_eq!(
        screen.matches("› mid correction").count(),
        1,
        "steered user prompt rendered zero times or duplicated after replay:\n{screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mid-turn steering TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("steer-echo:mid correction"),
        "steered reply missing from output"
    );

    let events = session_event_rows(&world.data_dir).await?;
    let submitted = submitted_rows(&events);
    assert_eq!(
        submitted.len(),
        13,
        "expected steered turn plus replay filler submissions: {events:?}"
    );
    assert_eq!(
        submitted[0].get("text").and_then(Value::as_str),
        Some("slow steer"),
        "unexpected first submission: {submitted:?}"
    );
    assert_eq!(
        submitted[1].get("text").and_then(Value::as_str),
        Some("mid correction"),
        "unexpected steered submission: {submitted:?}"
    );
    let first_turn = submitted[0].get("turn_id").and_then(Value::as_str);
    assert!(
        first_turn.is_some() && first_turn == submitted[1].get("turn_id").and_then(Value::as_str),
        "steered input did not join the active turn: {submitted:?}"
    );
    assert_eq!(
        submitted[1].get("steered").and_then(Value::as_bool),
        Some(true),
        "steering metadata missing: {submitted:?}"
    );
    let source_turn = submitted[1].get("source_turn_id").and_then(Value::as_str);
    assert!(
        source_turn.is_some() && source_turn != first_turn,
        "steered source queue metadata missing: {submitted:?}"
    );
    let cancelled = events
        .iter()
        .filter(|(kind, _)| kind == "prompt_cancel_requested" || kind == "prompt_cancelled")
        .count();
    assert_eq!(
        cancelled, 0,
        "native steering cancelled the active turn: {events:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn mid_turn_idle_requeue() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("steer-idle-turn-active");
    let mut scenario = base_scenario(&world);
    scenario.capabilities.mid_turn_steer = true;
    scenario.steer.accept = false;
    scenario.steer.texts_file = Some(world.path("steer-idle-texts").display().to_string());
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("slow steer".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: marker.display().to_string(),
                    content: "dispatched".into(),
                },
                Step::WaitSteer { count: Some(2) },
                text("steer-echo:missing"),
                finish(),
            ],
        },
        echo_script(),
    ];
    scenario.repeat_last_prompt = true;
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("slow steer\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("first idle\r")?;
    settle(150).await;
    pty.write_str("second idle\r")?;
    wait_screen(&pty, "steer-echo:missing", 5).await?;
    wait_screen(&pty, "echo(model-alpha): first idle", 5).await?;
    wait_screen(&pty, "echo(model-alpha): second idle", 5).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "idle steering requeue TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("echo(model-alpha): second idle"),
        "idle steered input missing from output"
    );
    let texts = std::fs::read_to_string(world.path("steer-idle-texts")).unwrap_or_default();
    let steered: Vec<&str> = texts.lines().collect();
    assert_eq!(
        steered.iter().filter(|line| **line == "first idle").count(),
        1,
        "idle steering input was re-forwarded or dropped: {steered:?}"
    );
    assert_eq!(
        steered
            .iter()
            .filter(|line| **line == "second idle")
            .count(),
        1,
        "follow-up steering input was re-forwarded or dropped: {steered:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn mid_turn_cancel_fallback() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("cancel-turn-active");
    let mut scenario = base_scenario(&world);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("slow cancel".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: marker.display().to_string(),
                    content: "dispatched".into(),
                },
                Step::WaitCancel,
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        },
        echo_script(),
    ];
    scenario.repeat_last_prompt = true;
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("slow cancel\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("follow up\r")?;
    wait_screen(&pty, "Cancelling turn", 2).await?;
    wait_screen(&pty, "echo(model-alpha): follow up", 5).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mid-turn fallback TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("echo(model-alpha): follow up"),
        "fallback prompt missing from output"
    );

    let events = session_event_rows(&world.data_dir).await?;
    let kinds: Vec<&str> = events.iter().map(|(kind, _)| kind.as_str()).collect();
    assert!(
        kinds.contains(&"prompt_cancel_requested"),
        "fallback did not request cancellation: {events:?}"
    );
    assert!(
        kinds.contains(&"prompt_cancelled"),
        "fallback cancellation was not persisted: {events:?}"
    );
    let submitted = submitted_rows(&events);
    assert_eq!(
        submitted.len(),
        2,
        "expected original plus fallback submissions: {events:?}"
    );
    assert_ne!(
        submitted[0].get("turn_id").and_then(Value::as_str),
        submitted[1].get("turn_id").and_then(Value::as_str),
        "fallback prompt reused the cancelled turn: {submitted:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn mid_turn_orchestration() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("orch-steer-turn-active");
    let mut lead = base_scenario(&world);
    lead.capabilities.mid_turn_steer = true;
    lead.capabilities.system_prompt = true;
    lead.steer.accept = true;
    lead.session_id = "sess-lead".into();
    lead.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::ExpectPromptContains {
                text: "slow steer".into(),
            },
            Step::WriteFile {
                path: marker.display().to_string(),
                content: "dispatched".into(),
            },
            Step::WaitSteer { count: Some(1) },
            Step::Delay { ms: 1500 },
            text("steer-echo:mid correction"),
            finish(),
        ],
    }];
    world.seed_fake_harness_as("lead", &lead, false);
    let worker = base_scenario(&world);
    world.seed_fake_harness_as("worker", &worker, false);

    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        ROWS,
    )?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("slow steer\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("mid correction\r")?;
    wait_screen(&pty, "mid correction", 2).await?;
    wait_screen(&pty, "steer-echo:mid correction", 6).await?;
    wait_screen(&pty, COMPOSER, 4).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "orchestrated mid-turn steering TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("steer-echo:mid correction"),
        "orchestrated steered reply missing from output"
    );

    let events = session_event_rows(&world.data_dir).await?;
    let submitted = submitted_rows(&events);
    assert_eq!(
        submitted.len(),
        2,
        "expected original plus steered submissions: {events:?}"
    );
    let first_turn = submitted[0].get("turn_id").and_then(Value::as_str);
    assert!(
        first_turn.is_some() && first_turn == submitted[1].get("turn_id").and_then(Value::as_str),
        "orchestrated steering did not join the active turn: {submitted:?}"
    );
    assert_eq!(
        submitted[1].get("steered").and_then(Value::as_bool),
        Some(true),
        "orchestrated steering metadata missing: {submitted:?}"
    );
    let cancelled = events
        .iter()
        .filter(|(kind, _)| kind == "prompt_cancel_requested" || kind == "prompt_cancelled")
        .count();
    assert_eq!(
        cancelled, 0,
        "orchestrated native steering cancelled the active turn: {events:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}
