use acpc_core::TierMode;
use acpc_e2e::db_fixtures::open_store;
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
