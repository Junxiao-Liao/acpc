use acpc_e2e::db_fixtures::open_store;

use super::support::*;

const BACKSPACE: &str = "\x7f";
const OPEN_THE_SESSION: &str = "open-the-session";

fn slow_program(world: &AcpcWorld) -> std::path::PathBuf {
    world
        .workspace
        .join(format!("slow-acp{}", std::env::consts::EXE_SUFFIX))
}

async fn save_a_slow_harness(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    let agent = slow_program(world);
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &agent)?;
    let scenario =
        pty_mock_scenario(&world.fixture_log).opens_once_file_exists(&world.path(OPEN_THE_SESSION));
    let pty = spawn_tui(world, &[("ACPC_FAKE_SCENARIO".into(), scenario.to_json())])?;
    wait_screen(&pty, "+ Add custom harness", 10).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    wait_for_marked_row(&pty, "+ Add custom harness").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Command", 5).await?;
    pty.write_str(&agent.display().to_string())?;
    acpc_e2e::tui_support::submit_add_harness_form(&pty).await?;
    wait_screen(&pty, "Trying and saving slow-acp", 5).await?;
    Ok(pty)
}

#[tokio::test]
async fn quitting_keeps_the_harness_that_is_being_saved() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = save_a_slow_harness(&world).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(5).await?.status.success());
    let harnesses = open_store(&world.data_dir).await?.list_harnesses().await?;
    let command = slow_program(&world).display().to_string();
    assert_eq!(harnesses["slow-acp"].command, command);
    Ok(())
}

#[tokio::test]
async fn cancelling_a_harness_save_keeps_the_form_and_saves_nothing() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = save_a_slow_harness(&world).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["Trying and saving slow-acp"], 5).await?;
    std::fs::write(world.path(OPEN_THE_SESSION), "")?;
    assert_screen(&pty, "Command");
    assert_screen_absent(&pty, "Saved slow-acp");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());

    let harnesses = open_store(&world.data_dir).await?.list_harnesses().await?;
    assert!(
        harnesses.is_empty(),
        "a cancelled save still stored a harness: {:?}",
        harnesses.keys()
    );
    Ok(())
}

#[tokio::test]
async fn a_cancelled_change_of_a_harness_can_be_discarded() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let agent = slow_program(&world);
    std::fs::copy(acpc_e2e::resolve_fake_acp_bin(), &agent)?;
    let scenario =
        pty_mock_scenario(&world.fixture_log).opens_once_file_exists(&world.path(OPEN_THE_SESSION));
    world.seed_fake_harness("main", &scenario);
    let before = open_store(&world.data_dir).await?.list_harnesses().await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    focus_row_down(&pty, "main", 4).await?;
    pty.write_str("e")?;
    wait_screen(&pty, "acpc › Harnesses › main", 5).await?;
    pty.write_str(&BACKSPACE.repeat(before["main"].command.len()))?;
    pty.write_str(&agent.display().to_string())?;
    wait_screen(&pty, "Esc save & close", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Trying and saving main", 5).await?;
    pty.write_str("typed while saving")?;
    pty.write(ESC)?;
    wait_screen(&pty, "Esc discard", 5).await?;
    assert_screen_absent(&pty, "typed while saving");
    pty.write(ESC)?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    close_overlay_with_esc(&pty, "ACP Registry").await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    let after = open_store(&world.data_dir).await?.list_harnesses().await?;
    assert_eq!(after, before);
    Ok(())
}
