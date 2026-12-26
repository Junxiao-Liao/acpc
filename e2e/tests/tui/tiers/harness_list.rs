use acpc_e2e::tui_support::{click_text, focused_row_text};

use crate::commands::support::*;

const PAGE_DOWN: &[u8] = b"\x1b[6~";
const HOME: &[u8] = b"\x1b[H";
const WHEEL_DOWN: &[u8] = b"\x1b[<65;30;10M";
const LONG_NAME: &str = "zz-provider-with-a-very-long-harness-name-for-reviews";

#[tokio::test]
async fn a_long_harness_list_stays_usable_in_a_small_terminal() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let echo = generic_echo_scenario(&world);
    seed_fake_harness_with_options(&world, "agent-00", &echo, true, false, None)?;
    for index in 1..16 {
        let name = format!("agent-{index:02}");
        seed_fake_harness_with_options(&world, &name, &echo, false, false, None)?;
    }
    seed_fake_harness_with_options(&world, LONG_NAME, &echo, false, false, None)?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Harness", 4).await?;

    pty.write(ENTER)?;
    wait_screen(&pty, "● agent-00", 4).await?;
    assert_screen(&pty, "↑↓ move · Enter pick · Esc close");
    pty.write(RIGHT)?;
    settle(150).await;
    assert_screen(&pty, "● agent-00");
    pty.write(PAGE_DOWN)?;
    pty.write(PAGE_DOWN)?;
    wait_screen(&pty, "for-reviews", 4).await?;

    pty.write(HOME)?;
    wait_screen(&pty, "● agent-00", 4).await?;
    pty.write(WHEEL_DOWN)?;
    settle(150).await;
    pty.write(ENTER)?;
    settle(250).await;
    let row = focused_row_text(&pty.screen_text(), "Harness").unwrap_or_default();
    assert!(
        row.contains("agent-01"),
        "the wheel did not move the list: {row}"
    );

    pty.write(ENTER)?;
    wait_screen(&pty, "● agent-01", 4).await?;
    click_text(&pty, "Esc close")?;
    wait_screen(&pty, "apply & close", 4).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Tiers updated", 6).await?;
    exit_success(pty, "long harness list TUI").await?;
    Ok(())
}
