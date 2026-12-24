use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{
    FakeModelSpec, FakeOptionSpec, FakeVersion, PromptScript, Scenario, Step,
};
use acpc_e2e::orchestration_support::read_jsonl;
use acpc_protocol::orchestration::Tier;

fn effort_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = standard_scenario(world, FakeVersion::V2);
    scenario.records_file = Some(world.path("effort-records.jsonl").display().to_string());
    scenario.record_config_options = true;
    scenario.controls.models = vec![FakeModelSpec {
        id: "model-alpha".into(),
        name: "Alpha".into(),
        description: None,
    }];
    scenario.controls.current_model = "model-alpha".into();
    scenario.controls.effort_options = ["low", "medium", "high"]
        .into_iter()
        .map(|value| FakeOptionSpec {
            value: value.into(),
            name: value.into(),
            description: None,
            group: None,
        })
        .collect();
    scenario.controls.current_effort = "medium".into();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Text {
                text: "effort applied".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }];
    scenario
}

#[tokio::test]
async fn default_effort_applies_without_explicit_model_and_tier_wins() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = effort_scenario(&world);
    world.seed_fake_harness_as("tiered-effort", &scenario, false);
    world.seed_fake_harness_as("plain-effort", &scenario, false);
    let store = db::open_store(&world.data_dir).await?;
    store
        .set_model_effort("tiered-effort", "", "low")
        .await
        .expect("harness default effort accepted");
    store
        .set_tier_model_effort(Tier::Lead, "tiered-effort", "", "high")
        .await
        .expect("tier default effort accepted");
    store
        .set_model_effort("plain-effort", "", "low")
        .await
        .expect("plain harness default effort accepted");
    drop(store);

    let tiered = world.prompt("tiered-effort", "use defaults").await;
    assert!(tiered.success(), "tiered prompt failed: {}", tiered.stderr);
    assert_eq!(tiered.stdout.trim(), "effort applied");
    let plain = world.prompt("plain-effort", "use defaults").await;
    assert!(plain.success(), "plain prompt failed: {}", plain.stderr);
    assert_eq!(plain.stdout.trim(), "effort applied");

    let rows = read_jsonl(&world.path("effort-records.jsonl"));
    let efforts: Vec<&str> = rows
        .iter()
        .filter(|row| {
            row["kind"].as_str() == Some("set_config") && row["config"].as_str() == Some("effort")
        })
        .filter_map(|row| row["value"].as_str())
        .collect();
    assert_eq!(
        efforts,
        vec!["high", "low"],
        "default effort precedence mismatch: {rows:?}"
    );
    assert!(
        !rows.iter().any(|row| {
            row["kind"].as_str() == Some("set_config") && row["config"].as_str() == Some("model")
        }),
        "an explicit model was selected while applying default effort: {rows:?}"
    );
    assert_eq!(
        db::scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM harness_model_effort WHERE model_id = ''",
        )
        .await?,
        2
    );
    assert_eq!(
        db::scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM tier_model_effort WHERE model_id = ''",
        )
        .await?,
        1
    );
    world.assert_clean_fixture();
    Ok(())
}
