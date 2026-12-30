use acpc_core::{MAX_NOTE_CHARACTERS, TierCandidate, TierMode};
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::tui_support::{click_text, focused_row_text, submit_add_harness_form};
use acpc_protocol::capabilities::SessionModel;

use crate::commands::support::*;

const SHIFT_TAB: &[u8] = b"\x1b[Z";

async fn wait_tier_mode(world: &AcpcWorld, expected: TierMode) -> anyhow::Result<()> {
    for _ in 0..40 {
        if open_store(&world.data_dir)
            .await?
            .load_settings()
            .await?
            .tier_mode
            == expected
        {
            return Ok(());
        }
        settle(75).await;
    }
    anyhow::bail!("tier mode {} was not saved", expected.as_str())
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
    settle(120).await;
    assert_screen(&pty, "Command");
    assert_screen_absent(&pty, "‹2-tier (Lead + Workers)›");

    pty.write_str(&mock.display().to_string())?;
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
        .replace_harness_models("main", models.to_vec())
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
    pty.write(LEFT)?;
    settle(120).await;
    let timeout_row = focused_row_text(&pty.screen_text(), "Task timeout").unwrap_or_default();
    assert!(
        timeout_row.contains("‹no limit›"),
        "task timeout wrapped below 0: {timeout_row}"
    );
    for _ in 0..12 {
        pty.write(RIGHT)?;
        settle(40).await;
    }
    let timeout_max = focused_row_text(&pty.screen_text(), "Task timeout").unwrap_or_default();
    assert!(
        timeout_max.contains("86400s"),
        "task timeout did not clamp at max: {timeout_max}"
    );

    click_text(&pty, "Add candidate")?;
    wait_screen(&pty, "Remove candidate", 4).await?;
    pty.write(UP)?;
    wait_screen(&pty, "‹Intelligence 5/10›", 4).await?;
    for _ in 0..8 {
        pty.write(LEFT)?;
        settle(40).await;
    }
    let intel_min = focused_row_text(&pty.screen_text(), "Intelligence").unwrap_or_default();
    assert!(
        intel_min.contains("‹Intelligence 1/10›"),
        "intelligence wrapped below 1: {intel_min}"
    );
    for _ in 0..12 {
        pty.write(RIGHT)?;
        settle(40).await;
    }
    let intel_max = focused_row_text(&pty.screen_text(), "Intelligence").unwrap_or_default();
    assert!(
        intel_max.contains("‹Intelligence 10/10›"),
        "intelligence wrapped above 10: {intel_max}"
    );

    focus_row_down(&pty, "default model", 12).await?;
    pty.write(DOWN)?;
    settle(100).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Load models (2 models)", 5).await?;
    focus_row_down(&pty, "Limit", 5).await?;
    pty.write(LEFT)?;
    settle(100).await;
    let limit_min = focused_row_text(&pty.screen_text(), "Limit").unwrap_or_default();
    assert!(
        limit_min.contains("‹no limit›"),
        "limit wrapped below 0: {limit_min}"
    );
    for _ in 0..20 {
        pty.write(RIGHT)?;
        settle(40).await;
    }
    let limit_max = focused_row_text(&pty.screen_text(), "Limit").unwrap_or_default();
    assert!(
        limit_max.contains("‹64 at once›"),
        "limit wrapped above 64: {limit_max}"
    );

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

    pty.write(UP)?;
    settle(120).await;
    pty.write(DOWN)?;
    settle(120).await;
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;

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
    pty.write(ENTER)?;
    settle(120).await;
    assert_screen(&pty, "Enter next · Esc cancel");
    assert_screen_absent(&pty, "Saved custom-agent");

    for _ in 0..4 {
        pty.write(ENTER)?;
        settle(80).await;
    }
    wait_screen(&pty, "Enter change", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Consumer subscription", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "API key or local", 4).await?;

    pty.write(ESC)?;
    wait_screen(&pty, "+ Add custom harness", 5).await?;
    pty.write_str("/")?;
    settle(120).await;
    assert_screen_absent(&pty, "Esc cancel");
    assert_screen_absent(&pty, "Esc clear search");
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
