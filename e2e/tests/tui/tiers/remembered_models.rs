use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::tui_support::focused_row_text;
use acpc_protocol::orchestration::Tier;

use crate::commands::support::*;

const REMEMBERED: [(&str, &str, &str); 2] = [
    ("main", "model-beta", "high"),
    ("lead", "model-alpha", "low"),
];

async fn remember_lead_models(world: &AcpcWorld) -> anyhow::Result<()> {
    let store = open_store(&world.data_dir).await?;
    for (harness, model, effort) in REMEMBERED {
        store
            .set_tier_preferences(Tier::Lead, harness, Some(model), Some(effort), None)
            .await?;
    }
    let mut settings = store.load_settings().await?;
    settings.lead_model = Some("model-beta".to_owned());
    store.save_settings(&settings).await
}

async fn assert_lead_models_remembered(
    world: &AcpcWorld,
    current: &str,
    current_model: &str,
) -> anyhow::Result<()> {
    let store = open_store(&world.data_dir).await?;
    for (harness, model, effort) in REMEMBERED {
        let remembered = store.get_tier_preferences(Tier::Lead, harness).await?;
        assert_eq!(remembered.model_id.as_deref(), Some(model), "{harness}");
        assert_eq!(remembered.effort.as_deref(), Some(effort), "{harness}");
    }
    let settings = store.load_settings().await?;
    assert_eq!(settings.lead_harness.as_deref(), Some(current));
    assert_eq!(settings.lead_model.as_deref(), Some(current_model));
    Ok(())
}

fn shows_harness_with_model(screen: &str, harness: &str, model: &str) -> bool {
    let harness_row = focused_row_text(screen, "Harness").unwrap_or_default();
    let model_row = screen
        .lines()
        .skip_while(|line| !line.contains('▸'))
        .find(|line| line.contains("Model"))
        .unwrap_or_default();
    harness_row.contains(harness) && model_row.contains(model)
}

async fn step_harness(
    pty: &PtySessionHandle,
    key: &[u8],
    harness: &str,
    model: &str,
) -> anyhow::Result<()> {
    pty.write(key)?;
    for _ in 0..100 {
        if shows_harness_with_model(&pty.screen_text(), harness, model) {
            return Ok(());
        }
        settle(50).await;
    }
    anyhow::bail!(
        "the lead harness is not {harness} with its remembered model {model}:\n{}",
        pty.screen_text()
    )
}

#[tokio::test]
async fn browsing_tier_harnesses_keeps_the_remembered_models() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    remember_lead_models(&world).await?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, "Harness defaults", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Harness", 4).await?;
    step_harness(&pty, RIGHT, "worker", "default").await?;
    step_harness(&pty, LEFT, "main", "model-beta").await?;
    assert_screen_absent(&pty, "● changed");
    step_harness(&pty, LEFT, "lead", "model-alpha").await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Tiers updated", 5).await?;
    exit_success(pty, "tiers browsing TUI").await?;

    assert_lead_models_remembered(&world, "lead", "model-alpha").await
}

#[tokio::test]
async fn a_new_default_harness_starts_with_its_own_model() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    remember_lead_models(&world).await?;

    let pty = spawn_tui(&world)?;
    wait_screen(&pty, "main/model-beta", 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (3)", 5).await?;
    focus_row_down(&pty, "lead", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "● lead", 6).await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    wait_screen(&pty, "lead/model-alpha", 5).await?;
    exit_success(pty, "default harness TUI").await?;
    assert_lead_models_remembered(&world, "lead", "model-alpha").await
}

#[tokio::test]
async fn a_session_starts_with_the_model_named_on_the_command_line() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let arguments = [
        "--cwd",
        &world.workspace.display().to_string(),
        "--data-dir",
        &world.data_dir.display().to_string(),
        "--model",
        "model-beta",
    ]
    .map(str::to_owned);
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &arguments,
        &[],
        &world.workspace,
        COLS,
        ROWS,
    )?;
    wait_screen(&pty, "main/model-beta", 10).await?;
    type_line(&pty, "hello").await?;
    wait_screen(&pty, "echo(model-alpha): hello", 10).await?;
    assert_screen(&pty, "main/model-beta/medium");
    assert_screen_absent(&pty, "main/model-alpha");
    exit_success(pty, "named model TUI").await?;
    Ok(())
}
