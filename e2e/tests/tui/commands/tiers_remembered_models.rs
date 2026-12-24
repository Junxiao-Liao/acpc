use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::tui_support::focused_row_text;
use acpc_protocol::orchestration::Tier;

use super::support::*;

async fn step_harness(
    pty: &PtySessionHandle,
    key: &[u8],
    harness: &str,
    model: &str,
) -> anyhow::Result<()> {
    pty.write(key)?;
    settle(250).await;
    let screen = pty.screen_text();
    let harness_row = focused_row_text(&screen, "Harness").unwrap_or_default();
    assert!(
        harness_row.contains(harness),
        "the lead harness is not {harness}:\n{screen}"
    );
    let model_row = screen
        .lines()
        .skip_while(|line| !line.contains('▸'))
        .find(|line| line.contains("Model"))
        .unwrap_or_default();
    assert!(
        model_row.contains(model),
        "harness {harness} does not show its remembered model {model}:\n{screen}"
    );
    Ok(())
}

#[tokio::test]
async fn browsing_tier_harnesses_keeps_the_remembered_models() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let store = open_store(&world.data_dir).await?;
    for (harness, model, effort) in [
        ("main", "model-beta", "high"),
        ("lead", "model-alpha", "low"),
    ] {
        store
            .set_tier_preferences(Tier::Lead, harness, Some(model), Some(effort), None)
            .await?;
    }
    drop(store);

    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, "model-beta", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Harness", 4).await?;
    step_harness(&pty, RIGHT, "worker", "default").await?;
    step_harness(&pty, LEFT, "main", "model-beta").await?;
    assert_screen_absent(&pty, "pending changes");
    step_harness(&pty, LEFT, "lead", "model-alpha").await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Tiers updated", 5).await?;
    exit_success(pty, "tiers browsing TUI").await?;

    let store = open_store(&world.data_dir).await?;
    for (harness, model, effort) in [
        ("main", "model-beta", "high"),
        ("lead", "model-alpha", "low"),
    ] {
        let remembered = store.get_tier_preferences(Tier::Lead, harness).await?;
        assert_eq!(remembered.model_id.as_deref(), Some(model), "{harness}");
        assert_eq!(remembered.effort.as_deref(), Some(effort), "{harness}");
    }
    assert_eq!(
        store.load_settings().await?.lead_harness.as_deref(),
        Some("lead")
    );
    Ok(())
}
