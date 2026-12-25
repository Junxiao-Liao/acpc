use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeModelSpec, FakeVersion, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::read_jsonl;

fn answer_script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

fn recorded_scenario(world: &AcpcWorld, id: &str) -> Scenario {
    let mut scenario = standard_scenario(world, FakeVersion::V2);
    scenario.session_id = format!("{id}-native");
    scenario.records_file = Some(world.path(&format!("{id}.jsonl")).display().to_string());
    scenario.record_config_options = true;
    scenario.prompt_at_most_once = false;
    scenario.repeat_last_prompt = true;
    scenario.prompts = vec![answer_script(vec![text("fixture answer"), finish()])];
    scenario
}

fn selected_values(world: &AcpcWorld, id: &str, option: &str) -> Vec<String> {
    read_jsonl(&world.path(&format!("{id}.jsonl")))
        .iter()
        .filter(|row| row["kind"] == "set_config" && row["config"] == option)
        .filter_map(|row| row["value"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn saved_lead_model_applies_only_to_the_lead_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for (id, model) in [("alpha", "alpha-model"), ("beta", "beta-model")] {
        let mut scenario = recorded_scenario(&world, id);
        scenario.controls.models = [model, "shared-model"]
            .into_iter()
            .map(|id| FakeModelSpec {
                id: id.into(),
                name: id.into(),
                description: None,
            })
            .collect();
        scenario.controls.current_model = "shared-model".into();
        scenario.attach = Some(AttachScript {
            steps: vec![
                Step::State {
                    state: "idle".into(),
                    stop_reason: None,
                },
                finish(),
            ],
            ..AttachScript::default()
        });
        world.seed_fake_harness_as(id, &scenario, id == "alpha");
    }
    let saved = world
        .run(
            &[
                "fusion",
                "set",
                "--mode",
                "1",
                "--lead",
                "alpha",
                "--lead-model",
                "alpha-model",
            ],
            15,
        )
        .await;
    assert!(saved.success(), "fusion set failed: {}", saved.stderr);

    let beta = world.prompt("beta", "answer").await;
    assert!(
        beta.success(),
        "beta launch failed: {}\n{}",
        beta.stderr,
        world.fixture_diagnostics()
    );
    let session = beta.session_id().expect("beta session id");
    let resumed = world
        .run_in(
            &["--resume", &session, "--prompt", "answer again"],
            &world.workspace,
            15,
        )
        .await;
    assert!(resumed.success(), "beta resume failed: {}", resumed.stderr);
    assert_eq!(
        selected_values(&world, "beta", "model"),
        Vec::<String>::new(),
        "the lead harness model was sent to another harness"
    );
    let bound = world.replay_events(&session, None).await;
    assert!(
        bound
            .iter()
            .filter(|event| event["kind"] == "harness_bound")
            .all(|event| event["model_id"] == "shared-model"),
        "{bound:?}"
    );

    let alpha = world.prompt("alpha", "answer").await;
    assert!(alpha.success(), "alpha launch failed: {}", alpha.stderr);
    assert_eq!(selected_values(&world, "alpha", "model"), ["alpha-model"]);
    world.assert_clean_fixture();
    Ok(())
}
