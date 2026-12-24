use super::support::*;
use acpc_e2e::db_fixtures as db;
use acpc_e2e::orchestration_support::read_jsonl;

fn mode_options(values: &[&str]) -> Vec<FakeOptionSpec> {
    values
        .iter()
        .map(|value| FakeOptionSpec {
            value: (*value).into(),
            name: (*value).into(),
            description: None,
            group: None,
        })
        .collect()
}

fn mode_scenario(world: &AcpcWorld, modes: &[&str], current: &str) -> Scenario {
    let mut scenario = base_scenario(world);
    scenario.records_file = Some(
        world
            .path("approval-mode-records.jsonl")
            .display()
            .to_string(),
    );
    scenario.record_config_options = true;
    scenario.controls.modes = mode_options(modes);
    scenario.controls.current_mode = current.into();
    scenario.prompts = vec![echo_script()];
    scenario.repeat_last_prompt = true;
    scenario
}

fn mode_records(world: &AcpcWorld) -> Vec<String> {
    read_jsonl(&world.path("approval-mode-records.jsonl"))
        .iter()
        .filter(|row| {
            row["kind"].as_str() == Some("set_config") && row["config"].as_str() == Some("mode")
        })
        .filter_map(|row| row["value"].as_str().map(str::to_owned))
        .collect()
}

fn assert_order(values: &[String], expected: &[&str]) {
    let mut position = 0;
    for wanted in expected {
        position = values[position..]
            .iter()
            .position(|value| value == wanted)
            .map_or_else(
                || panic!("missing mode transition {wanted}: {values:?}"),
                |index| position + index + 1,
            );
        if position > values.len() {
            panic!("mode transition {wanted} outside records: {values:?}");
        }
    }
}

#[tokio::test]
async fn unsupported_native_auto_is_skipped_when_cycling() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(
        &world,
        &["manual", "acceptEdits", "bypassPermissions"],
        "manual",
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "mode:Manual", 10).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Allow Edits", 5).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Bypass", 5).await?;
    assert!(
        !pty.screen_text().contains("mode:Auto"),
        "auto remained in the cycle without native support:\n{}",
        pty.screen_text()
    );
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Manual", 5).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    let values = mode_records(&world);
    assert_order(&values, &["acceptEdits", "bypassPermissions", "manual"]);
    assert!(
        !values
            .iter()
            .any(|value| value == "auto" || value == "more_auto"),
        "unsupported native auto was sent: {values:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn native_auto_alias_is_sent_when_supported() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(
        &world,
        &["manual", "acceptEdits", "more_auto", "bypassPermissions"],
        "manual",
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "mode:Manual", 10).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Allow Edits", 5).await?;
    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "mode:Auto", 5).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    let values = mode_records(&world);
    assert_order(&values, &["acceptEdits", "more_auto"]);
    assert!(
        !values.iter().any(|value| value == "auto"),
        "synthetic auto mode was sent instead of the native alias: {values:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn persisted_auto_falls_back_to_harness_default_honestly() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(
        &world,
        &["manual", "acceptEdits", "bypassPermissions"],
        "acceptEdits",
    );
    world.seed_fake_harness("main", &scenario);
    let store = db::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "auto".into();
    store.save_settings(&settings).await?;
    drop(store);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "mode:Allow Edits", 10).await?;
    assert!(
        !pty.screen_text().contains("mode:Auto"),
        "unsupported persisted auto was displayed as active:\n{}",
        pty.screen_text()
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    let values = mode_records(&world);
    assert!(
        !values
            .iter()
            .any(|value| value == "auto" || value == "more_auto"),
        "unsupported persisted auto was sent: {values:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}
