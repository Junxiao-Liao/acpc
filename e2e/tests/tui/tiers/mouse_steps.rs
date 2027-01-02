use acpc_e2e::tui_support::{click_text, focused_row_text, mouse_click};

use crate::commands::support::*;

async fn click_in_focused_row(
    pty: &PtySessionHandle,
    label: &str,
    arrow: &str,
    expected: &str,
) -> anyhow::Result<()> {
    let row = focused_row_text(&pty.screen_text(), label)
        .ok_or_else(|| anyhow::anyhow!("{label} is not focused\n{}", pty.screen_text()))?;
    let line = pty
        .screen_text()
        .lines()
        .position(|line| line == row)
        .expect("focused row on screen");
    let column = row
        .chars()
        .position(|shown| arrow.contains(shown))
        .ok_or_else(|| anyhow::anyhow!("no {arrow} in {row:?}"))?;
    pty.write(&mouse_click(
        u16::try_from(column + 1)?,
        u16::try_from(line + 1)?,
    ))?;
    wait_screen(pty, expected, 4).await
}

#[tokio::test]
async fn the_mouse_changes_the_same_tier_values_as_the_arrow_keys() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;

    click_text(&pty, "3-tier")?;
    wait_screen(&pty, "‹3-tier (Lead + Middle + Workers)›", 4).await?;
    click_text(&pty, "3-tier")?;
    click_text(&pty, "Required")?;
    wait_screen(&pty, "‹Required›", 4).await?;
    assert_screen(&pty, "‹3-tier (Lead + Middle + Workers)›");
    click_text(&pty, "Optional")?;
    wait_screen(&pty, "‹Optional›", 4).await?;
    click_text(&pty, "2-tier")?;
    wait_screen(&pty, "‹2-tier (Lead + Workers)›", 4).await?;
    click_text(&pty, "Required")?;
    wait_screen(&pty, "‹Required›", 4).await?;
    click_text(&pty, "Optional")?;
    wait_screen(&pty, "‹Optional›", 4).await?;

    click_text(&pty, "no limit")?;
    wait_screen(&pty, "‹60s›", 4).await?;
    click_in_focused_row(&pty, "Task timeout", "‹", "‹no limit›").await?;
    click_in_focused_row(&pty, "Task timeout", "›", "‹60s›").await?;

    click_text(&pty, "Add candidate")?;
    wait_screen(&pty, "Remove candidate", 4).await?;
    pty.write(UP)?;
    wait_screen(&pty, "‹Intelligence 5/10›", 4).await?;
    click_in_focused_row(&pty, "Intelligence", "›", "‹Intelligence 6/10›").await?;
    click_in_focused_row(&pty, "Intelligence", "‹", "‹Intelligence 5/10›").await?;
    assert_screen(&pty, "Remove candidate");

    pty.write(ESC)?;
    wait_screen(&pty, "Tiers updated", 6).await?;
    exit_success(pty, "tiers mouse TUI").await?;
    Ok(())
}
