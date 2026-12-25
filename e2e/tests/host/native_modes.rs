use acpc_e2e::acpc_world::{AcpcWorld, parse_jsonl};
use acpc_e2e::fake_acp_spec::{FakeOptionSpec, PromptScript, Scenario, finish, text};
use acpc_e2e::host_client::launch_host;
use serde_json::json;

#[tokio::test]
async fn host_session_uses_the_client_policy_without_a_native_manual_mode() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let records = world.path("fixture.jsonl");
    let mut fixture = Scenario::v2().session("host-mode-session");
    fixture.log_file = Some(world.fixture_log.display().to_string());
    fixture.records_file = Some(records.display().to_string());
    fixture.record_config_options = true;
    fixture.controls.modes = [
        ("read-only", "Read Only"),
        ("auto", "Default"),
        ("full-access", "Full Access"),
    ]
    .into_iter()
    .map(|(value, name)| FakeOptionSpec {
        value: value.into(),
        name: name.into(),
        description: None,
        group: None,
    })
    .collect();
    fixture.controls.current_mode = "auto".into();
    fixture.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("fixture answer"), finish()],
    }];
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
    let selected = parse_jsonl(&std::fs::read_to_string(&records)?)
        .into_iter()
        .filter(|row| row["kind"] == "set_config" && row["config"] == "mode")
        .filter_map(|row| row["value"].as_str().map(str::to_owned))
        .collect::<Vec<_>>();
    assert_eq!(selected, ["read-only", "full-access", "read-only"]);
    world.assert_clean_fixture();
    Ok(())
}
