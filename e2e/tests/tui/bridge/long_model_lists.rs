use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::bridge_host::FakeBridgeHost;
use acpc_e2e::fake_acp_spec::{FakeModelSpec, FakeVersion};
use acpc_e2e::interactive::InteractiveRun;

const MODELS: usize = 5000;

#[tokio::test]
async fn a_very_long_list_of_models_follows_the_registration() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.controls.models = (0..MODELS)
        .map(|index| FakeModelSpec {
            id: format!("model-{index}"),
            name: format!("Model {index}"),
            description: Some("what this model is good at ".repeat(5)),
        })
        .collect();
    scenario.controls.current_model = "model-0".into();
    world.seed_fake_harness("bridged", &scenario);
    let host = FakeBridgeHost::bind().await?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "bridged"])
        .args(["--remote-control", &host.origin])
        .args(["--remote-control-token", "long-list-token"]);
    let mut run = InteractiveRun::spawn(command)?;
    let mut work = host.receive_registration().await?;
    assert_eq!(
        work.registration["controls"]["models"]
            .as_array()
            .map(Vec::len),
        Some(0)
    );
    work.confirm_with_larger_messages().await?;
    let followed = work
        .wait_for("the list of models", |message| {
            message["type"] == "controls"
        })
        .await?;
    let models = followed["controls"]["models"].as_array().map(Vec::len);
    assert_eq!(models, Some(MODELS));
    run.write_line("/model").await?;
    run.wait_stderr_count(&format!("Model {}", MODELS - 1), 1, 10)
        .await?;
    run.close_stdin();
    assert_eq!(run.wait_exit(10).await?, Some(0), "{}", run.stderr_text());
    Ok(())
}
