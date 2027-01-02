use acpc_core::TierMode;
use acpc_e2e::acpc_world::harness_is_closed;
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::RpcErrorSpec;
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::tui_support::{CTRL_C, click_text};

use anyhow::Context;

use crate::commands::support::*;

async fn wait_saved_tier_mode(data_dir: &Path, expected: TierMode) -> anyhow::Result<()> {
    wait_until(
        &format!("the saved tier mode {}", expected.as_str()),
        async || {
            let saved = open_store(data_dir).await?.load_settings().await?.tier_mode;
            anyhow::ensure!(saved == expected, "{}", saved.as_str());
            Ok(())
        },
    )
    .await
}

async fn wait_harness_closed(pid_file: &Path) -> anyhow::Result<()> {
    wait_until(
        "the end of the harness of the cancelled change",
        async || {
            anyhow::ensure!(harness_is_closed(pid_file), "it is still running");
            Ok(())
        },
    )
    .await
}

fn one_answer(answer: &str) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text(answer), finish()],
    }
}

fn seed_refusing_harness(world: &AcpcWorld) -> anyhow::Result<PathBuf> {
    let echo = generic_echo_scenario(world);
    seed_fake_harness_with_options(world, "main", &echo, true, false, None)?;
    let gate = world.path("refuse-the-session");
    let mut refusing = echo.opens_once_file_exists(&gate);
    refusing.session_new_error = Some(RpcErrorSpec {
        code: -32603,
        message: "this harness refuses new sessions".into(),
        data: None,
    });
    seed_fake_harness_with_options(world, "refusing", &refusing, false, false, None)?;
    Ok(gate)
}

async fn step_tier_mode(pty: &PtySessionHandle, expected_label: &str) -> anyhow::Result<()> {
    open_tiers(pty).await?;
    pty.write(RIGHT)?;
    wait_screen(pty, expected_label, 5).await?;
    wait_screen(pty, "● changed", 5).await
}

async fn open_tiers(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_line(pty, "/tiers").await?;
    wait_screen(pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(pty, &["Loading"], 6).await
}

async fn set_default_model(
    pty: &PtySessionHandle,
    harness: &str,
    model: &str,
) -> anyhow::Result<()> {
    focus_row_down(pty, harness, 6).await?;
    press_and_wait_for_text(pty, ENTER, "Load models").await?;
    press_and_wait_for_marked_row(pty, DOWN).await?;
    press_and_wait_for_text(pty, ENTER, "Default model · ").await?;
    pty.write_str(model)?;
    wait_screen(pty, model, 5).await?;
    press_and_wait_until_gone(pty, ENTER, "Default model · ").await?;
    Ok(())
}

async fn change_lead_harness(pty: &PtySessionHandle, harness: &str) -> anyhow::Result<()> {
    open_tiers(pty).await?;
    focus_row_down(pty, "Harness", 4).await?;
    pty.write(RIGHT)?;
    wait_screen(pty, harness, 5).await?;
    pty.write(ESC)?;
    Ok(())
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
    let gate = seed_refusing_harness(&world)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello before the switch").await?;
    wait_screen(&pty, "echo(model-alpha): hello before the switch", 10).await?;

    open_tiers(&pty).await?;
    focus_row_down(&pty, "Harness", 4).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "‹refusing›", 5).await?;
    set_default_model(&pty, "main", "model-beta").await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Applying the tiers", 5).await?;
    type_line(&pty, "/theme light").await?;
    type_line(&pty, "for the new harness").await?;
    wait_screen(&pty, "1 queued", 5).await?;
    std::fs::write(&gate, "")?;
    wait_screen(&pty, "The tiers could not be changed", 15).await?;
    assert_screen(&pty, "▸ for the new harness");
    assert_screen_absent(&pty, "1 queued");

    let store = open_store(&world.data_dir).await?;
    let settings = store.load_settings().await?;
    let harnesses = store.load_registry().await?;
    let main = harnesses.harnesses.get("main").context("harness main")?;
    assert_eq!(
        main.default_model(),
        None,
        "the default model of a harness was kept although the change failed"
    );
    assert_ne!(
        settings.lead_harness.as_deref(),
        Some("refusing"),
        "a lead harness that failed to start was kept as the default"
    );
    assert_eq!(
        settings.theme, "light",
        "a theme chosen during the failed change was undone"
    );
    pty.write(CTRL_C)?;
    wait_screen(&pty, COMPOSER, 10).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, "Esc discard", 5).await?;
    assert_screen(&pty, "this harness refuses new sessions");
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER, 10).await?;
    exit_success(pty, "failed tiers TUI").await?;
    Ok(())
}

#[tokio::test]
async fn refused_tiers_open_again_with_the_edits_and_the_error() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::write(seed_refusing_harness(&world)?, "")?;
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "hello before the switch").await?;
    wait_screen(&pty, "echo(model-alpha)", 10).await?;

    change_lead_harness(&pty, "refusing").await?;
    wait_screen(&pty, "Esc discard", 15).await?;
    assert_screen(&pty, "The tiers could not be changed");
    assert_screen(&pty, "refuses new sessions");
    focus_row_down(&pty, "refusing", 4).await?;

    pty.write(LEFT)?;
    wait_screen(&pty, "‹main›", 5).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "Esc discard", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;

    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, "Esc close", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    assert_screen_absent(&pty, "● changed");
    assert_screen_absent(&pty, "The tiers could not be changed");
    exit_success(pty, "refused tiers TUI").await?;
    Ok(())
}

#[tokio::test]
async fn a_prompt_entered_during_a_lead_change_goes_to_the_new_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut old = generic_echo_scenario(&world);
    old.prompts = vec![one_answer("the old harness answered")];
    seed_fake_harness_with_options(&world, "main", &old, true, false, None)?;
    let gate = world.path("open-the-session");
    let mut new = generic_echo_scenario(&world).opens_once_file_exists(&gate);
    new.prompts = vec![one_answer("the new harness answered")];
    seed_fake_harness_with_options(&world, "newer", &new, false, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello before the switch").await?;
    wait_screen(&pty, "the old harness answered", 10).await?;

    change_lead_harness(&pty, "newer").await?;
    wait_screen(&pty, "Applying the tiers", 5).await?;
    type_line(&pty, "hello during the switch").await?;
    wait_screen(&pty, "1 queued", 5).await?;
    std::fs::write(&gate, "")?;
    wait_screen(&pty, "the new harness answered", 15).await?;
    assert_screen_absent(&pty, "1 queued");

    exit_success(pty, "prompt during a tier change TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn cancelling_a_lead_change_keeps_the_running_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let echo = generic_echo_scenario(&world);
    seed_fake_harness_with_options(&world, "main", &echo, true, false, None)?;
    let slow_pid = world.path("slow.pid");
    let mut slow = echo
        .clone()
        .opens_once_file_exists(&world.path("never-written"));
    slow.pid_file = Some(slow_pid.display().to_string());
    seed_fake_harness_with_options(&world, "slow", &slow, false, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello before the switch").await?;
    wait_screen(&pty, "echo(model-alpha): hello before the switch", 10).await?;

    change_lead_harness(&pty, "slow").await?;
    wait_screen(&pty, "Applying the tiers", 5).await?;
    wait_for_file(&slow_pid, 5).await?;
    type_line(&pty, "hello after the cancel").await?;
    wait_screen(&pty, "1 queued", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Cancelled", 5).await?;
    wait_harness_closed(&slow_pid).await?;
    assert_screen(&pty, "▸ hello after the cancel");
    pty.write(ENTER)?;
    wait_screen(&pty, "echo(model-alpha): hello after the cancel", 10).await?;

    let settings = open_store(&world.data_dir).await?.load_settings().await?;
    assert_ne!(
        settings.lead_harness.as_deref(),
        Some("slow"),
        "a cancelled lead change was kept as the default"
    );
    exit_success(pty, "cancelled tiers TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_start_goes_on_with_tiers_saved_meanwhile_and_again_with_a_new_lead() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let mut slow =
        generic_echo_scenario(&world).opens_once_file_exists(&world.path("never-written"));
    let slow_pid = world.path("slow.pid");
    slow.pid_file = Some(slow_pid.display().to_string());
    seed_fake_harness_with_options(&world, "main", &slow, true, false, None)?;
    let mut new = generic_echo_scenario(&world);
    new.prompts = vec![one_answer("the new harness answered")];
    seed_fake_harness_with_options(&world, "newer", &new, false, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello during the start").await?;
    wait_screen(&pty, "Connecting to main", 5).await?;
    wait_for_file(&slow_pid, 5).await?;
    let first_start = std::fs::read_to_string(&slow_pid)?;

    step_tier_mode(&pty, "2-tier").await?;
    pty.write(ESC)?;
    wait_saved_tier_mode(&world.data_dir, TierMode::TwoTier).await?;
    wait_screen(&pty, "Tiers updated", 5).await?;
    assert_screen(&pty, "◌ hello during the start");
    assert_eq!(std::fs::read_to_string(&slow_pid)?, first_start);
    assert!(!harness_is_closed(&slow_pid), "the start was stopped");

    change_lead_harness(&pty, "newer").await?;
    wait_screen(&pty, "the new harness answered", 15).await?;
    assert_screen(&pty, "› hello during the start");
    wait_harness_closed(&slow_pid).await?;
    assert_eq!(std::fs::read_to_string(&slow_pid)?, first_start);
    exit_success(pty, "tiers during a start TUI").await?;
    Ok(())
}
