use acpc_core::{ConcurrencyLimit, TierCandidate, TierMode, TierSetup};
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::{AttachScript, Step};

use super::support::*;

const BACKSPACE: &str = "\x7f";

async fn setup_with_main_in_every_tier(world: &AcpcWorld) -> anyhow::Result<TierSetup> {
    let store = open_store(&world.data_dir).await?;
    let main = TierCandidate::new("main").with_model(Some("model-alpha".to_owned()));
    let setup = TierSetup {
        tier_mode: TierMode::TwoTier,
        lead_harness: Some("main".to_owned()),
        lead_model: Some("model-beta".to_owned()),
        lead_effort: Some("high".to_owned()),
        worker_candidates: vec![main, TierCandidate::new("other")],
        concurrency_limits: vec![ConcurrencyLimit {
            harness_id: "main".to_owned(),
            model_id: None,
            max_concurrent: 3,
        }],
        allow_automated_workers: true,
        ..store.load_tier_setup().await?
    };
    store
        .save_tier_setup(setup.clone(), Vec::new(), None)
        .await?;
    Ok(setup)
}

async fn edit_name_of_main(pty: &PtySessionHandle, keys: &str) -> anyhow::Result<()> {
    focus_row_down(pty, "main", 4).await?;
    pty.write_str("e")?;
    wait_screen(pty, "acpc › Harnesses › main", 5).await?;
    focus_row_down(pty, "Name", 6).await?;
    pty.write_str(keys)?;
    wait_screen(pty, "Esc save & close", 5).await?;
    pty.write(ESC)?;
    Ok(())
}

async fn open_connect_of_two_harnesses(
    world: &AcpcWorld,
) -> anyhow::Result<(PtySessionHandle, TierSetup)> {
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        steps: vec![text("still at work"), finish()],
        ..PromptScript::default()
    }];
    scenario.repeat_last_prompt = true;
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
    world.seed_fake_harness("main", &scenario);
    world.seed_fake_harness("other", &scenario);
    let setup = setup_with_main_in_every_tier(world).await?;
    let pty = spawn_tui(world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (2)", 5).await?;
    Ok((pty, setup))
}

#[tokio::test]
async fn a_renamed_harness_keeps_its_place_in_the_tiers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (pty, setup) = Box::pin(open_connect_of_two_harnesses(&world)).await?;
    let earlier = world.prompt("main", "earlier question").await;
    let earlier = earlier.session_id().expect("earlier session");

    edit_name_of_main(&pty, "-2").await?;
    wait_screen(&pty, "Saved main-2", 10).await?;
    let store = open_store(&world.data_dir).await?;
    let names: Vec<String> = store.list_harnesses().await?.into_keys().collect();
    assert_eq!(names, ["main-2", "other"]);
    let renamed = serde_json::to_string(&setup)?.replace("\"main\"", "\"main-2\"");
    assert_eq!(
        serde_json::to_string(&store.load_tier_setup().await?)?,
        renamed
    );
    drop(store);

    close_overlay_with_esc(&pty, "ACP Registry").await?;
    pty.write_str("hello\r")?;
    wait_screen(&pty, "still at work", 10).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());

    let continued = world
        .run(&["--resume", &earlier, "--prompt", "next question"], 15)
        .await;
    assert!(continued.success(), "{continued:?}");
    assert_eq!(continued.stdout.trim(), "still at work");
    let events = world.replay_events(&earlier, None).await;
    let harnesses: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "harness_bound")
        .filter_map(|event| event["harness_id"].as_str())
        .collect();
    assert_eq!(harnesses[..2], ["main", "main-2"], "{events:?}");
    Ok(())
}

#[tokio::test]
async fn a_name_that_cannot_be_used_changes_no_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (pty, setup) = Box::pin(open_connect_of_two_harnesses(&world)).await?;
    let store = open_store(&world.data_dir).await?;
    let before = store.list_harnesses().await?;
    drop(store);

    for (keys, reason) in [
        (" two!", "may only contain letters"),
        (
            &format!("{}other", BACKSPACE.repeat(4)),
            "there is already a harness 'other'",
        ),
    ] {
        edit_name_of_main(&pty, keys).await?;
        wait_screen(&pty, reason, 5).await?;
        wait_screen(&pty, "Esc discard", 5).await?;
        pty.write(ESC)?;
        wait_screen(&pty, "Configured (2)", 5).await?;
    }

    pty.write_str("n")?;
    wait_screen(&pty, "Enter next", 5).await?;
    pty.write_str("other --flag")?;
    acpc_e2e::tui_support::submit_add_harness_form(&pty).await?;
    wait_screen(&pty, "there is already a harness 'other'", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Configured (2)", 5).await?;

    let store = open_store(&world.data_dir).await?;
    assert_eq!(store.list_harnesses().await?, before);
    assert_eq!(store.load_tier_setup().await?, setup);
    drop(store);
    close_overlay_with_esc(&pty, "ACP Registry").await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
