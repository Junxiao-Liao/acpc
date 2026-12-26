use acpc_e2e::acpc_world::{AcpcWorld, session_notices, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeModelSpec, FakeVersion, PromptScript, Scenario, finish, text,
};
use acpc_e2e::orchestration_support::read_jsonl;
use anyhow::Context;
use serde_json::{Value, json};

fn answering_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = standard_scenario(world, FakeVersion::V1);
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    scenario.records_file = Some(world.path("records.jsonl").display().to_string());
    scenario.record_session_params = true;
    scenario.prompt_at_most_once = false;
    scenario.repeat_last_prompt = true;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("answer"), finish()],
    }];
    scenario
}

fn opened_folders(world: &AcpcWorld) -> Vec<Value> {
    read_jsonl(&world.path("records.jsonl"))
        .into_iter()
        .filter(|row| matches!(row["kind"].as_str(), Some("session_new" | "session_attach")))
        .map(|row| row["additional_directories"].clone())
        .collect()
}

async fn add_folders(world: &AcpcWorld, folders: &[&str]) {
    for folder in folders {
        let added = world
            .run_in(&["config", "add-dir", folder], &world.workspace, 10)
            .await;
        assert!(added.success(), "{added:?}");
    }
}

#[tokio::test]
async fn every_session_of_the_lead_gets_the_additional_folders() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = answering_scenario(&world);
    scenario.capabilities.additional_directories = true;
    world.seed_fake_harness("main", &scenario);
    let shared = world.workspace.join("shared");
    std::fs::create_dir(&shared)?;
    add_folders(&world, &["shared", "unmounted"]).await;
    let notice = format!(
        "Additional folders not found: {}",
        dunce::canonicalize(&world.workspace)?
            .join("unmounted")
            .display()
    );
    let first = world.prompt("main", "first").await;
    assert!(first.success(), "{first:?}");
    assert!(first.stderr.contains(&notice), "{first:?}");
    let id = first.session_id().context("session id")?;
    let resumed = world
        .run(&["--resume", &id, "--prompt", "second"], 15)
        .await;
    assert!(resumed.success(), "{resumed:?}");
    let expected = json!([dunce::canonicalize(&shared)?]);
    assert_eq!(opened_folders(&world), [expected.clone(), expected]);
    let events = world.replay_events(&id, None).await;
    assert_eq!(session_notices(&events), [&notice, &notice]);
    Ok(())
}

#[tokio::test]
async fn a_harness_that_cannot_use_additional_folders_is_named() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &answering_scenario(&world));
    std::fs::create_dir(world.workspace.join("shared"))?;
    add_folders(&world, &["shared"]).await;
    let completed = world.prompt("main", "first").await;
    assert!(completed.success(), "{completed:?}");
    let shared = dunce::canonicalize(world.workspace.join("shared"))?;
    let notice = format!(
        "This harness cannot use the additional folders: {}",
        shared.display()
    );
    assert!(completed.stderr.contains(&notice), "{completed:?}");
    assert_eq!(opened_folders(&world), [Value::Null]);
    Ok(())
}

#[tokio::test]
async fn a_saved_model_that_is_gone_does_not_stop_the_start() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = answering_scenario(&world);
    scenario.controls.models = vec![FakeModelSpec {
        id: "model-now".into(),
        name: "Now".into(),
        description: None,
    }];
    scenario.controls.current_model = "model-now".into();
    world.seed_fake_harness("main", &scenario);
    let store = acpc_core::LocalEventStore::open(&world.data_dir).await?;
    store
        .set_harness_default_model("main", Some("model-gone"))
        .await?;
    drop(store);
    let notice = "The model model-gone is not available. Using model-now";
    let first = world.prompt("main", "first").await;
    assert!(first.success(), "{first:?}");
    assert!(first.stderr.contains(notice), "{first:?}");
    let id = first.session_id().context("session id")?;
    let resumed = world
        .run(&["--resume", &id, "--prompt", "second"], 15)
        .await;
    assert!(resumed.success(), "{resumed:?}");
    let events = world.replay_events(&id, None).await;
    assert_eq!(session_notices(&events), [notice, notice]);
    let bound: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "harness_bound")
        .map(|event| &event["model_id"])
        .collect();
    assert_eq!(bound, ["model-now"]);
    let typed = world
        .prompt_extra("main", "third", &["--model", "model-gone"])
        .await;
    assert!(!typed.success(), "{typed:?}");
    assert!(
        typed.stderr.contains("unknown model model-gone"),
        "{typed:?}"
    );
    let store = acpc_core::LocalEventStore::open(&world.data_dir).await?;
    let registry = store.load_registry().await?;
    let saved = registry.harness("main")?.default_model();
    assert_eq!(saved, Some("model-gone"));
    Ok(())
}
