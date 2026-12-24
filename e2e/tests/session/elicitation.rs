use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{ElicitStep, FakeVersion, PromptScript, Scenario, Step};
use acpc_e2e::interactive::InteractiveRun;
use serde_json::{Value, json};

const MARKER: &str = "form-marker-not-secret";

fn valid_schema() -> Value {
    json!({
        "type": "object",
        "title": "Implementation details",
        "properties": {
            "choice": {"type": "string", "enum": ["opt-a", "opt-b"], "default": "opt-a", "title": "Approach"},
            "note": {"type": "string", "minLength": 2, "maxLength": 80, "default": "default-note"},
            "flag": {"type": "boolean", "default": true},
            "count": {"type": "integer", "minimum": 1, "maximum": 5, "default": 3},
        },
        "required": ["choice", "note", "flag", "count"],
    })
}

fn invalid_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "choice": {"type": "string", "enum": ["opt-a"], "oneOf": [{"const": "opt-a", "title": "A"}]},
        },
        "required": ["choice"],
    })
}

fn elicit_form(id: &str, schema: Value) -> Step {
    Step::Elicit(ElicitStep {
        id: id.into(),
        mode: "form".into(),
        message: "Choose ordinary non-secret implementation details".into(),
        requested_schema: Some(schema),
        ..ElicitStep::default()
    })
}

fn elicitation_scenario(world: &AcpcWorld, headless: bool) -> Scenario {
    let mut scenario = standard_scenario(world, FakeVersion::V2);
    scenario.session_id = "elicitation-session".into();
    scenario.expect_elicitation_capability = Some(!headless);
    scenario.reject_unmatched_responses = true;
    scenario.validate_prompt_shape = false;
    scenario
}

fn accepted_content() -> Value {
    json!({"choice": "opt-b", "note": MARKER, "flag": true, "count": 4})
}

fn rejected_then_accepted_forms_prompt() -> PromptScript {
    PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps: vec![
            Step::Elicit(ElicitStep {
                id: "el-url".into(),
                mode: "url".into(),
                message: "Authorize externally".into(),
                url: Some("https://example.invalid/authorize".into()),
                elicitation_id: Some("external-1".into()),
                expect_error_code: Some(-32602),
                ..ElicitStep::default()
            }),
            Step::Elicit(ElicitStep {
                id: "el-bad-schema".into(),
                mode: "form".into(),
                message: "Choose ordinary non-secret implementation details".into(),
                requested_schema: Some(invalid_schema()),
                expect_error_code: Some(-32602),
                ..ElicitStep::default()
            }),
            Step::Elicit(ElicitStep {
                id: "el-form".into(),
                mode: "form".into(),
                message: "Choose ordinary non-secret implementation details".into(),
                requested_schema: Some(valid_schema()),
                expect_action: Some("accept".into()),
                expect_content: Some(accepted_content()),
                ..ElicitStep::default()
            }),
            Step::Text {
                text: "elicitation finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }
}

fn assert_redacted_form_history(events: &[Value]) {
    let forms: Vec<&Value> = events
        .iter()
        .filter(|event| {
            matches!(
                event["kind"].as_str(),
                Some("elicitation_requested") | Some("elicitation_resolved")
            )
        })
        .collect();
    let kinds: Vec<&str> = forms
        .iter()
        .filter_map(|event| event["kind"].as_str())
        .collect();
    assert_eq!(
        kinds,
        vec!["elicitation_requested", "elicitation_resolved"],
        "elicitation event sequence mismatch: {events:?}"
    );
    assert_eq!(forms[1]["outcome"].as_str(), Some("accepted"));
    assert_eq!(
        forms[0]["card"]["decision_id"].as_str(),
        forms[1]["decision_id"].as_str(),
        "elicitation decision id mismatch"
    );
    let serialized = serde_json::to_string(events).unwrap_or_default();
    for forbidden in [
        "default-note",
        "opt-a",
        "requestedSchema",
        "Implementation details",
    ] {
        assert!(
            !serialized.contains(forbidden),
            "form schema material leaked {forbidden}: {serialized}"
        );
    }
    let answers = forms[1]["answers"].as_array().cloned().unwrap_or_default();
    let choice = answers
        .iter()
        .find(|row| row["question"].as_str() == Some("Approach"));
    assert_eq!(
        choice.and_then(|row| row["answer"].as_str()),
        Some("opt-b"),
        "chosen answer missing: {answers:?}"
    );
    let note = answers
        .iter()
        .find(|row| row["question"].as_str() == Some("note"));
    assert_eq!(
        note.and_then(|row| row["answer"].as_str()),
        Some(MARKER),
        "note answer missing: {answers:?}"
    );
}

#[tokio::test]
async fn interactive_form_validation_and_schema_redaction() {
    let world = AcpcWorld::new();
    let mut scenario = elicitation_scenario(&world, false);
    scenario.prompts = vec![rejected_then_accepted_forms_prompt()];
    world.seed_fake_harness("elicit", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "elicit", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.write_line("hello").await.expect("write prompt");
    run.wait_stderr_count(
        "Input requested: Choose ordinary non-secret implementation details",
        1,
        10,
    )
    .await
    .expect("form rendered");
    run.write_line(&format!(
        "/answer {{\"choice\":\"wrong\",\"note\":\"{MARKER}\",\"flag\":true,\"count\":4}}"
    ))
    .await
    .expect("write invalid answer");
    run.wait_stderr_count(
        "That answer does not match the requested form; the form is still open.",
        1,
        10,
    )
    .await
    .expect("validation failure rendered");
    run.write_line(&format!(
        "/answer {{\"choice\":\"opt-b\",\"note\":\"{MARKER}\",\"flag\":true,\"count\":4}}"
    ))
    .await
    .expect("write valid answer");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_eq!(
        code,
        Some(0),
        "elicitation CLI failed: {}",
        run.stderr_text()
    );
    assert_eq!(run.stdout_text(), "elicitation finished");
    let stderr = run.stderr_text();
    assert!(
        stderr.contains("credentials")
            && stderr.contains("choice (string, required")
            && stderr.contains("opt-a"),
        "form rendering incomplete: {stderr}"
    );
    assert!(
        !stderr.contains(MARKER),
        "submitted answer was echoed to stderr: {stderr}"
    );
    world.assert_clean_fixture();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).expect("session id");
    let events = world.replay_events(&session_id, None).await;
    assert_redacted_form_history(&events);
}

#[tokio::test]
async fn headless_form_is_rejected_as_unsupported() {
    let world = AcpcWorld::new();
    let mut scenario = elicitation_scenario(&world, true);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps: vec![
            Step::Elicit(ElicitStep {
                id: "el-headless".into(),
                mode: "form".into(),
                message: "Choose ordinary non-secret implementation details".into(),
                requested_schema: Some(valid_schema()),
                expect_error_code: Some(-32601),
                ..ElicitStep::default()
            }),
            Step::Text {
                text: "headless finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }];
    world.seed_fake_harness("elicit", &scenario);
    let completed = world.prompt("elicit", "hello").await;
    assert!(
        completed.success(),
        "headless elicitation failed: stderr={} fixture={}",
        completed.stderr,
        world.fixture_diagnostics()
    );
    assert_eq!(completed.stdout, "headless finished");
    world.assert_clean_fixture();
}

#[tokio::test]
async fn malformed_form_is_rejected_before_rendering() {
    let world = AcpcWorld::new();
    let mut scenario = elicitation_scenario(&world, false);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("hello".into()),
        ack: None,
        steps: vec![
            elicit_form(
                "el-malformed",
                json!({"type": "object", "properties": {"broken": {"type": "nonesuch"}}}),
            ),
            Step::Text {
                text: "malformed finished".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }];
    if let Step::Elicit(step) = &mut scenario.prompts[0].steps[0] {
        step.expect_error_code = Some(-32602);
    }
    world.seed_fake_harness("elicit", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "elicit", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.write_line("hello").await.expect("write prompt");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_eq!(
        code,
        Some(0),
        "malformed form failed: {}",
        run.stderr_text()
    );
    assert_eq!(run.stdout_text(), "malformed finished");
    assert!(
        !run.stderr_text().contains("Input requested:"),
        "malformed form rendered: {}",
        run.stderr_text()
    );
    world.assert_clean_fixture();
}
