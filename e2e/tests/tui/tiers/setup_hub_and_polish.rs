use acpc_core::{MAX_NOTE_CHARACTERS, TierCandidate, TierMode};
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::tui_support::{click_text, focused_row_text, submit_add_harness_form};
use acpc_protocol::capabilities::SessionModel;

use crate::commands::support::*;

const SHIFT_TAB: &[u8] = b"\x1b[Z";

async fn wait_tier_mode(world: &AcpcWorld, expected: TierMode) -> anyhow::Result<()> {
    wait_until(
        &format!("the saved tier mode {}", expected.as_str()),
        async || {
            let store = open_store(&world.data_dir).await?;
            let saved = store.load_settings().await?.tier_mode;
            anyhow::ensure!(saved == expected, "{}", saved.as_str());
            Ok(())
        },
    )
    .await
}

async fn wait_for_focused_value(
    pty: &PtySessionHandle,
    label: &str,
    value: &str,
) -> anyhow::Result<()> {
    wait_until_screen(
        pty,
        &format!("{value:?} in the focused row {label:?}"),
        |screen| focused_row_text(screen, label).is_some_and(|row| row.contains(value)),
    )
    .await?;
    Ok(())
}

async fn step_beyond_the_end(
    pty: &PtySessionHandle,
    label: &str,
    [key, way_back]: [&[u8]; 2],
    [last, before_last]: [&str; 2],
) -> anyhow::Result<()> {
    const MORE_THAN_ALL_VALUES: usize = 20;
    pty.write(&key.repeat(MORE_THAN_ALL_VALUES))?;
    pty.write(way_back)?;
    wait_for_focused_value(pty, label, before_last).await?;
    pty.write(key)?;
    wait_for_focused_value(pty, label, last).await
}

#[tokio::test]
async fn setup_hub_tabs_switch_apply_and_sync_harnesses() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mock = world.workspace.join("extra-acp");
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &mock)?;
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    assert_screen(&pty, "Harnesses");
    assert_screen(&pty, "Tiers");
    assert_screen(&pty, "Tab tabs");

    pty.write(RIGHT)?;
    wait_screen(&pty, "‹2-tier (Lead + Workers)›", 5).await?;
    wait_screen(&pty, "● changed", 5).await?;

    pty.write(TAB)?;
    wait_screen(&pty, "Configured (3)", 5).await?;
    wait_tier_mode(&world, TierMode::TwoTier).await?;

    pty.write_str("n")?;
    wait_screen(&pty, "Command", 5).await?;
    pty.write(TAB)?;
    pty.write_str(&mock.display().to_string())?;
    wait_screen(&pty, "extra-acp", 5).await?;
    assert_screen(&pty, "Command");
    assert_screen_absent(&pty, "‹2-tier (Lead + Workers)›");
    submit_add_harness_form(&pty).await?;
    wait_screen(&pty, "Saved extra-acp", 10).await?;
    wait_screen(&pty, "Configured (4)", 8).await?;

    click_text(&pty, "Tiers")?;
    wait_screen(&pty, "extra-acp", 5).await?;

    pty.write(SHIFT_TAB)?;
    wait_screen(&pty, "Configured (4)", 5).await?;

    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    exit_success(pty, "setup hub tabs TUI").await?;
    Ok(())
}

#[tokio::test]
async fn tiers_always_shows_load_models_and_clamps_numeric_steppers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let store = open_store(&world.data_dir).await?;
    let models = ["model-alpha", "model-beta"].map(|id| SessionModel {
        id: id.to_owned(),
        name: id.to_owned(),
        description: None,
    });
    store
        .replace_harness_models("worker", models.to_vec())
        .await?;
    drop(store);

    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;

    pty.write(RIGHT)?;
    wait_screen(&pty, "‹2-tier (Lead + Workers)›", 5).await?;

    focus_row_down(&pty, "Task timeout", 5).await?;
    step_beyond_the_end(&pty, "Task timeout", [LEFT, RIGHT], ["‹no limit›", "‹60s›"]).await?;
    step_beyond_the_end(
        &pty,
        "Task timeout",
        [RIGHT, LEFT],
        ["‹86400s›", "‹21600s›"],
    )
    .await?;

    click_text(&pty, "Add candidate")?;
    wait_screen(&pty, "Remove candidate", 4).await?;
    pty.write(UP)?;
    wait_screen(&pty, "‹Intelligence 5/10›", 4).await?;
    step_beyond_the_end(
        &pty,
        "Intelligence",
        [LEFT, RIGHT],
        ["‹Intelligence 1/10›", "‹Intelligence 2/10›"],
    )
    .await?;
    step_beyond_the_end(
        &pty,
        "Intelligence",
        [RIGHT, LEFT],
        ["‹Intelligence 10/10›", "‹Intelligence 9/10›"],
    )
    .await?;

    focus_row_down(&pty, "worker", 12).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Load models (2 models)", 5).await?;
    focus_row_down(&pty, "Limit", 5).await?;
    step_beyond_the_end(&pty, "Limit", [LEFT, RIGHT], ["‹no limit›", "‹1 at once›"]).await?;
    step_beyond_the_end(
        &pty,
        "Limit",
        [RIGHT, LEFT],
        ["‹64 at once›", "‹48 at once›"],
    )
    .await?;

    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    exit_success(pty, "tiers clamp and load models TUI").await?;
    Ok(())
}

#[tokio::test]
async fn leaving_note_row_commits_snapshot_and_shows_counter() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let store = open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.tier_mode = TierMode::TwoTier;
    setup.allow_automated_workers = true;
    setup.worker_candidates = vec![TierCandidate::new("worker")];
    store.save_tier_setup(setup, Vec::new(), None).await?;
    drop(store);

    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, "Esc close", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Note", 12).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Enter done", 3).await?;
    pty.write_str("fast reads")?;
    let expected_counter = format!("10/{MAX_NOTE_CHARACTERS}");
    wait_screen(&pty, &expected_counter, 3).await?;

    press_and_wait_for_marked_row(&pty, UP).await?;
    press_and_wait_for_marked_row(&pty, DOWN).await?;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    wait_screen(&pty, "Tiers updated", 5).await?;

    let saved = open_store(&world.data_dir).await?.load_tier_setup().await?;
    assert_eq!(
        saved.worker_candidates[0].note.as_deref(),
        Some("fast reads"),
        "note reverted to stale snapshot after moving off row and pressing Esc"
    );
    exit_success(pty, "stale note snapshot TUI").await?;
    Ok(())
}

#[tokio::test]
async fn tiers_empty_state_opens_harnesses_tab_and_form_enter_advances() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, "Connect a harness", 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;

    pty.write(TAB)?;
    wait_screen(&pty, "Open Harnesses", 5).await?;
    assert_screen(&pty, "no harness configured");

    pty.write(ENTER)?;
    wait_screen(&pty, "+ Add custom harness", 5).await?;

    pty.write(ENTER)?;
    wait_screen(&pty, "Command", 5).await?;
    assert_screen(&pty, "Enter next · Esc cancel");
    pty.write_str("custom-agent")?;
    wait_screen(&pty, "custom-agent", 4).await?;
    for _ in 0..5 {
        assert_screen(&pty, "Enter next · Esc cancel");
        assert_screen_absent(&pty, "Saved custom-agent");
        press_and_wait_for_marked_row(&pty, ENTER).await?;
    }
    wait_screen(&pty, "Enter change", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Consumer subscription", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "API key or local", 4).await?;

    pty.write(ESC)?;
    wait_screen(&pty, "+ Add custom harness", 5).await?;
    pty.write_str("/")?;
    pty.write(ESC)?;
    assert!(pty.wait_exit(5).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn tiers_defaults_expands_label_column_for_long_harness_names() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let long_id = "long-agent-name-preview";
    let store = open_store(&world.data_dir).await?;
    store
        .upsert_harness(
            long_id,
            &acpc_core::Harness {
                command: acpc_e2e::resolve_fake_acp_bin().display().to_string(),
                args: Vec::new(),
                env: std::collections::BTreeMap::new(),
                login: None,
                consumer_subscription: false,
                default_model: None,
            },
        )
        .await?;
    drop(store);

    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    wait_screen(&pty, "Harness defaults", 5).await?;

    let screen = pty.screen_text();
    let row = screen
        .lines()
        .skip_while(|line| !line.contains("Harness defaults"))
        .skip(1)
        .find(|line| line.contains(long_id))
        .unwrap_or_default();
    assert!(
        !row.trim_start().starts_with("Harness "),
        "long harness name fell back to generic Harness label: {row}"
    );
    assert!(
        row.contains(long_id),
        "long harness name missing from defaults row: {row}"
    );

    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    exit_success(pty, "long harness label column TUI").await?;
    Ok(())
}
