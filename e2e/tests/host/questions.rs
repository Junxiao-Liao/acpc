use acpc_e2e::waiting::LONGEST_WAIT;
use std::time::Duration;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{ElicitStep, PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::{HostClient, launch_host};
use anyhow::Context;
use serde_json::{Value, json};
use tokio::time::{sleep, timeout};

fn storage_questions() -> Value {
    json!({
        "type": "object",
        "properties": {
            "question_1": {
                "type": "string",
                "title": "Which storage engine?",
                "oneOf": [{"const": "sqlite", "title": "SQLite"}],
            },
            "question_1_other": {"type": "string", "title": "Another engine", "minLength": 1},
            "question_1_note": {"type": "string", "title": "Note about the engine"},
            "question_2": {
                "type": "array",
                "title": "Which platforms?",
                "items": {"anyOf": [
                    {"const": "linux", "title": "Linux"},
                    {"const": "macos", "title": "macOS"},
                ]},
                "minItems": 1,
            },
            "question_2_other": {"type": "string", "title": "Another platform", "minLength": 1},
            "question_3": {"type": "string", "title": "Which file name?", "minLength": 1},
            "question_3_other": {"type": "string", "title": "Which folder?"},
            "question_3_note": {"type": "string", "title": "Why this name?"},
        },
        "required": ["question_3_note"],
    })
}

fn own_answers() -> Value {
    json!({
        "question_1_other": "DuckDB",
        "question_1_note": "It reads the exported files",
        "question_2": ["linux"],
        "question_2_other": "FreeBSD",
        "question_3_note": "It sorts well",
    })
}

fn asking_scenario() -> Scenario {
    let mut scenario = Scenario::v2();
    scenario.prompts = vec![PromptScript {
        expect_text: Some("start".into()),
        ack: None,
        steps: vec![
            Step::Elicit(ElicitStep {
                id: "storage".into(),
                mode: "form".into(),
                message: "Some questions about storage".into(),
                requested_schema: Some(storage_questions()),
                expect_action: Some("accept".into()),
                expect_content: Some(own_answers()),
                ..ElicitStep::default()
            }),
            text("answers received"),
            finish(),
        ],
    }];
    scenario
}

async fn event_where(
    client: &HostClient,
    session: &str,
    fits: impl Fn(&Value) -> bool,
) -> anyhow::Result<Value> {
    timeout(LONGEST_WAIT, async {
        loop {
            let events = client.events(session, Some(0)).await?;
            let rows = events.body.as_array().context("event list")?;
            if let Some(found) = rows.iter().find(|row| fits(row)) {
                return Ok(found.clone());
            }
            sleep(Duration::from_millis(50)).await;
        }
    })
    .await
    .context("the expected event never came")?
}

#[tokio::test]
async fn free_text_fields_name_the_question_they_belong_to() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("asking", &asking_scenario());
    let (host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness": "asking", "workspace": "."}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    let session = created.body["id"].as_str().context("session ID")?;
    let submitted = client.submit_prompt(session, "start").await?;
    assert_eq!(submitted.status, 202, "{submitted:?}");
    let asked = event_where(&client, session, |event| {
        event["kind"] == "elicitation_requested"
    })
    .await?;
    let decision = asked["card"]["decision_id"]
        .as_str()
        .context("decision ID")?;
    let path = format!("/api/sessions/{session}/forms/{decision}");

    let form = client.get(&path).await?;
    let parts: Vec<_> = form.body["fields"]
        .as_array()
        .context("form fields")?
        .iter()
        .map(|field| {
            let name = field["name"].as_str().unwrap_or_default();
            let belongs_to = field["part_of"]["question"].as_str();
            (name, belongs_to, field["part_of"]["part"].as_str())
        })
        .collect();
    assert_eq!(
        parts,
        [
            ("question_1", None, None),
            ("question_1_other", Some("question_1"), Some("own_answer")),
            ("question_1_note", Some("question_1"), Some("note")),
            ("question_2", None, None),
            ("question_2_other", Some("question_2"), Some("own_answer")),
            ("question_3", None, None),
            ("question_3_other", None, None),
            ("question_3_note", None, None),
        ],
        "{form:?}"
    );

    let resolved = client
        .post_json(&path, json!({"action": "accept", "content": own_answers()}))
        .await?;
    assert!(resolved.ok(), "{resolved:?}");
    event_where(&client, session, |event| {
        event["update"]["content"]["text"] == "answers received"
    })
    .await?;
    let log = std::fs::read_to_string(world.path("asking.log")).unwrap_or_default();
    assert!(log.is_empty(), "{log}");
    let outcome = host.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    Ok(())
}
