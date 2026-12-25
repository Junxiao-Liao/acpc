use acpc_core::TierMode;
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::RpcErrorSpec;
use acpc_e2e::tui_support::{CTRL_C, click_text};

use super::support::*;

async fn wait_saved_tier_mode(data_dir: &Path, expected: TierMode) -> anyhow::Result<()> {
    for _ in 0..40 {
        if open_store(data_dir).await?.load_settings().await?.tier_mode == expected {
            return Ok(());
        }
        settle(75).await;
    }
    anyhow::bail!("tier mode {} was not saved", expected.as_str())
}

async fn step_tier_mode(pty: &PtySessionHandle, expected_label: &str) -> anyhow::Result<()> {
    type_line(pty, "/tiers").await?;
    wait_screen(pty, TOPOLOGY, 5).await?;
    wait_screen_clear(pty, &["Loading"], 6).await?;
    pty.write(RIGHT)?;
    wait_screen(pty, expected_label, 5).await?;
    wait_screen(pty, "pending changes", 5).await
}

#[tokio::test]
async fn leaving_tiers_with_the_mouse_or_ctrl_c_applies_the_edits() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    step_tier_mode(&pty, "2-tier").await?;
    click_text(&pty, "apply & close")?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    wait_saved_tier_mode(&world.data_dir, TierMode::TwoTier).await?;

    step_tier_mode(&pty, "3-tier").await?;
    pty.write(CTRL_C)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    wait_saved_tier_mode(&world.data_dir, TierMode::ThreeTier).await?;

    exit_success(pty, "tiers closing TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn tiers_that_could_not_be_applied_are_not_kept() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let echo = generic_echo_scenario(&world);
    seed_fake_harness_with_options(&world, "main", &echo, true, false, None)?;
    let mut refusing = echo.clone();
    refusing.session_new_error = Some(RpcErrorSpec {
        code: -32603,
        message: "this harness refuses new sessions".into(),
        data: None,
    });
    seed_fake_harness_with_options(&world, "refusing", &refusing, false, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello before the switch").await?;
    wait_screen(&pty, COMPOSER, 10).await?;

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TOPOLOGY, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Harness", 4).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "refusing", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Tier update failed", 15).await?;

    let settings = open_store(&world.data_dir).await?.load_settings().await?;
    assert_ne!(
        settings.lead_harness.as_deref(),
        Some("refusing"),
        "a lead harness that failed to start was kept as the default"
    );
    pty.write(CTRL_C)?;
    wait_screen(&pty, COMPOSER, 10).await?;
    exit_success(pty, "failed tiers TUI").await?;
    Ok(())
}
