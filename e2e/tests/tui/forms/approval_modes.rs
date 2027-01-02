use super::support::*;
use acpc_e2e::db_fixtures as db;
use acpc_e2e::orchestration_support::read_jsonl;

pub(super) const MANUAL: (&str, &str) = ("manual", "Manual");
pub(super) const ACCEPT_EDITS: (&str, &str) = ("acceptEdits", "Allow Edits");
const CHANGES_TO: &str = " → ";
const MORE_AUTO: (&str, &str) = ("more_auto", "Auto");
pub(super) const BYPASS_PERMISSIONS: (&str, &str) = ("bypassPermissions", "Bypass");

fn mode_options(modes: &[(&str, &str)]) -> Vec<FakeOptionSpec> {
    modes
        .iter()
        .map(|(value, name)| FakeOptionSpec {
            value: (*value).into(),
            name: (*name).into(),
            description: None,
            group: None,
        })
        .collect()
}

pub(super) fn mode_scenario(world: &AcpcWorld, modes: &[(&str, &str)], current: &str) -> Scenario {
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

pub(super) fn mode_records(world: &AcpcWorld) -> Vec<String> {
    read_jsonl(&world.path("approval-mode-records.jsonl"))
        .iter()
        .filter(|row| {
            row["kind"].as_str() == Some("set_config") && row["config"].as_str() == Some("mode")
        })
        .filter_map(|row| row["value"].as_str().map(str::to_owned))
        .collect()
}

pub(super) fn bottom_row(screen: &str) -> &str {
    screen.lines().last().unwrap_or_default()
}

fn mode_is_in_force(screen: &str, mode: &str) -> bool {
    let bottom = bottom_row(screen);
    bottom.contains(mode) && !bottom.contains(CHANGES_TO)
}

pub(super) async fn wait_for_mode(pty: &PtySessionHandle, mode: &str) -> anyhow::Result<String> {
    wait_until_screen(pty, &format!("the mode {mode:?} in force"), |screen| {
        mode_is_in_force(screen, mode)
    })
    .await
}

pub(super) async fn step_to_mode(pty: &PtySessionHandle, mode: &str) -> anyhow::Result<String> {
    let awaited = format!("the mode {mode:?} in force");
    press_and_wait_until(pty, SHIFT_TAB, &awaited, |screen| {
        mode_is_in_force(screen, mode)
    })
    .await
}

pub(super) async fn step_to_planned_mode(
    pty: &PtySessionHandle,
    mode: &str,
) -> anyhow::Result<String> {
    let planned = format!("{mode}  ");
    let awaited = format!("the mode {mode:?} as the next one");
    press_and_wait_until(pty, SHIFT_TAB, &awaited, |screen| {
        let bottom = bottom_row(screen);
        let next = bottom.split_once(CHANGES_TO).map(|(_, next)| next);
        next.is_some_and(|next| next.contains(&planned))
    })
    .await
}

pub(super) async fn connect_with_message(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, COMPOSER_BEFORE_A_SESSION, 10).await?;
    send_and_wait_for_the_end(pty, "hello", "echo(model-alpha): hello").await?;
    Ok(())
}

pub(super) async fn allow_the_update(pty: &PtySessionHandle, answer: &str) -> anyhow::Result<()> {
    wait_screen(pty, "Update notes", 8).await?;
    wait_until_early_answers_count().await;
    pty.write(ENTER)?;
    wait_screen(pty, answer, 8).await?;
    wait_screen(pty, COMPOSER, 8).await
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
        &[MANUAL, ACCEPT_EDITS, BYPASS_PERMISSIONS],
        "manual",
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    connect_with_message(&pty).await?;
    wait_for_mode(&pty, "Manual").await?;
    step_to_mode(&pty, "Allow Edits").await?;
    let screen = step_to_mode(&pty, "Bypass").await?;
    assert!(
        !bottom_row(&screen).contains("Auto"),
        "auto remained in the cycle without native support:\n{screen}"
    );
    step_to_mode(&pty, "Manual").await?;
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
async fn quick_presses_step_through_every_mode_in_order() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(
        &world,
        &[MANUAL, ACCEPT_EDITS, BYPASS_PERMISSIONS],
        "manual",
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    connect_with_message(&pty).await?;
    let cycle = [
        ("acceptEdits", "Allow Edits"),
        ("bypassPermissions", "Bypass"),
        ("manual", "Manual"),
    ];
    let presses = cycle.repeat(8);
    for (_, badge) in &presses {
        step_to_mode(&pty, badge).await?;
    }
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    let expected = presses.iter().map(|(mode, _)| *mode).collect::<Vec<_>>();
    assert_eq!(
        mode_records(&world),
        expected,
        "a quick press repeated or skipped a mode"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn native_auto_alias_is_sent_when_supported() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(
        &world,
        &[MANUAL, ACCEPT_EDITS, MORE_AUTO, BYPASS_PERMISSIONS],
        "manual",
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    connect_with_message(&pty).await?;
    wait_for_mode(&pty, "Manual").await?;
    step_to_mode(&pty, "Allow Edits").await?;
    step_to_mode(&pty, "Auto").await?;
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
async fn persisted_auto_falls_back_to_manual_and_is_shown_as_manual() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(
        &world,
        &[MANUAL, ACCEPT_EDITS, BYPASS_PERMISSIONS],
        "acceptEdits",
    );
    world.seed_fake_harness("main", &scenario);
    let store = db::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "auto".into();
    store.save_settings(&settings).await?;
    drop(store);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_for_mode(&pty, "Auto").await?;
    connect_with_message(&pty).await?;
    let screen = wait_for_mode(&pty, "Manual").await?;
    assert!(
        !bottom_row(&screen).contains("Auto"),
        "unsupported persisted auto was displayed as active:\n{screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    assert_eq!(
        mode_records(&world),
        ["manual"],
        "persisted auto did not resolve to the harness manual mode"
    );
    world.assert_clean_fixture();
    Ok(())
}

pub(super) fn permission_script(prompt: &str, answer: &str) -> PromptScript {
    PromptScript {
        expect_text: Some(prompt.into()),
        ack: None,
        steps: vec![
            Step::Permission(PermissionStep {
                id: format!("{prompt}-permission"),
                title: "Update notes".into(),
                command: Some("update-notes write".into()),
                expect_outcome: Some("selected".into()),
                expect_option_id: Some("once".into()),
                ..PermissionStep::default()
            }),
            text(answer),
            finish(),
        ],
    }
}

#[tokio::test]
async fn harness_without_a_manual_mode_starts_and_follows_the_client_policy() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let mut scenario = mode_scenario(&world, &[("build", "Build"), ("plan", "Plan")], "build");
    scenario.prompts = vec![
        permission_script("ask me", "asked and answered"),
        permission_script("go ahead", "answered without asking"),
    ];
    scenario.repeat_last_prompt = false;
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_for_mode(&pty, "Manual").await?;
    pty.write_str("ask me\r")?;
    allow_the_update(&pty, "asked and answered").await?;
    for badge in ["Allow Edits", "Bypass"] {
        step_to_mode(&pty, badge).await?;
    }
    send_and_wait_for_the_end(&pty, "go ahead", "answered without asking").await?;
    for badge in ["Build", "Plan", "Manual"] {
        step_to_mode(&pty, badge).await?;
    }
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    assert_eq!(
        mode_records(&world),
        ["plan", "build"],
        "client policies changed the harness mode, or manual kept plan mode"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn harness_with_only_looser_modes_is_shown_in_its_own_mode() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(
        &world,
        &[("auto", "Agent"), ("full-access", "Full Access")],
        "full-access",
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    connect_with_message(&pty).await?;
    let screen = wait_for_mode(&pty, "Agent").await?;
    assert!(
        !bottom_row(&screen).contains("Manual"),
        "a stricter mode than the one in force was displayed:\n{screen}"
    );
    step_to_mode(&pty, "Full Access").await?;
    step_to_mode(&pty, "Agent").await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    assert_eq!(mode_records(&world), ["auto", "full-access", "auto"]);
    world.assert_clean_fixture();
    Ok(())
}
