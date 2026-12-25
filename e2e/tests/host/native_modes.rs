use acpc_e2e::acpc_world::{AcpcWorld, parse_jsonl};
use acpc_e2e::fake_acp_spec::{FakeOptionSpec, PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::{SseStream, launch_host};
use serde_json::{Value, json};

const MODES: [(&str, &str); 3] = [
    ("read-only", "Read Only"),
    ("auto", "Default"),
    ("full-access", "Full Access"),
];

fn fixture_with_modes(world: &AcpcWorld, steps: Vec<Step>) -> anyhow::Result<Scenario> {
    std::fs::create_dir(world.workspace.join("project"))?;
    let mut fixture = Scenario::v2().session("host-mode-session");
    fixture.log_file = Some(world.fixture_log.display().to_string());
    fixture.records_file = Some(world.path("fixture.jsonl").display().to_string());
    fixture.record_config_options = true;
    fixture.controls.modes = MODES
        .map(|(value, name)| FakeOptionSpec {
            value: value.into(),
            name: name.into(),
            description: None,
            group: None,
        })
        .into();
    fixture.controls.current_mode = "auto".into();
    fixture.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }];
    Ok(fixture)
}

async fn modes_shown_until_answer(events: &mut SseStream) -> anyhow::Result<Vec<Value>> {
    let mut shown = Vec::new();
    while let Some(event) = events.next_event(10).await? {
        let row: Value = serde_json::from_str(&event.data)?;
        let update = &row["update"];
        match update["sessionUpdate"].as_str() {
            Some("current_mode_update") => shown.push(update["currentModeId"].clone()),
            Some("config_option_update") => {
                shown.push(update["configOptions"][0]["currentValue"].clone());
            }
            _ if row["kind"] == "prompt_finished" => return Ok(shown),
            _ => {}
        }
    }
    anyhow::bail!("the event stream ended before the turn: {shown:?}")
}

#[tokio::test]
async fn an_options_report_of_the_harness_does_not_hide_the_client_policy() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let options = MODES.map(|(value, name)| json!({"value": value, "name": name}));
    let report = json!({
        "sessionUpdate": "config_option_update",
        "configOptions": [{
            "configId": "mode",
            "name": "Mode",
            "category": "mode",
            "type": "select",
            "currentValue": "read-only",
            "options": options,
        }],
    });
    let steps = vec![
        Step::Update { update: report },
        text("fixture answer"),
        finish(),
    ];
    let fixture = fixture_with_modes(&world, steps)?;
    world.seed_fake_harness("fixture", &fixture);

    let (_host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"fixture","workspace":"project"}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    let id = created.body["id"].as_str().expect("session id").to_owned();
    let changed = client
        .post_json(
            &format!("/api/sessions/{id}/mode"),
            json!({"mode_id": "allow_edits"}),
        )
        .await?;
    assert_eq!(changed.body["mode_id"], "allow_edits", "{changed:?}");
    let mut events = client.stream_sse(&id).await?;
    let submitted = client.submit_prompt(&id, "answer").await?;
    assert!(submitted.ok(), "{submitted:?}");
    let shown = modes_shown_until_answer(&mut events).await?;
    assert!(
        shown.contains(&json!("read-only")) && shown.last() == Some(&json!("allow_edits")),
        "the client policy was hidden by the harness mode: {shown:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn host_session_uses_the_client_policy_without_a_native_manual_mode() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let fixture = fixture_with_modes(&world, vec![text("fixture answer"), finish()])?;
    world.seed_fake_harness("fixture", &fixture);

    let (_host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"fixture","workspace":"project"}))
        .await?;
    assert_eq!(created.status, 201, "{created:?}");
    let id = created.body["id"].as_str().expect("session id").to_owned();
    for (requested, applied) in [
        ("allow_edits", "allow_edits"),
        ("full-access", "full-access"),
        ("manual", "manual"),
    ] {
        let changed = client
            .post_json(
                &format!("/api/sessions/{id}/mode"),
                json!({"mode_id":requested}),
            )
            .await?;
        assert_eq!(changed.status, 200, "{changed:?}");
        assert_eq!(changed.body["mode_id"], applied);
    }
    let selected = parse_jsonl(&std::fs::read_to_string(world.path("fixture.jsonl"))?)
        .into_iter()
        .filter(|row| row["kind"] == "set_config" && row["config"] == "mode")
        .filter_map(|row| row["value"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(selected, ["read-only", "full-access", "read-only"]);
    world.assert_clean_fixture();
    Ok(())
}
