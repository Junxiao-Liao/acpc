use acpc_core::Harness;
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::tui_support::{CTRL_C, HOME, click_text, focused_row_text};
use acpc_protocol::capabilities::SessionModel;

use super::support::*;

async fn saved_harness(world: &AcpcWorld) -> anyhow::Result<Harness> {
    open_store(&world.data_dir)
        .await?
        .list_harnesses()
        .await?
        .remove("main")
        .ok_or_else(|| anyhow::anyhow!("the harness main is gone"))
}

async fn open_form_of_main(pty: &PtySessionHandle) -> anyhow::Result<()> {
    focus_row_down(pty, "main", 4).await?;
    pty.write_str("e")?;
    wait_screen(pty, "acpc › Harnesses › main", 5).await
}

#[tokio::test]
async fn leaving_the_harness_form_saves_valid_changes_only() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &pty_mock_scenario(&world.fixture_log));
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (1)", 5).await?;

    open_form_of_main(&pty).await?;
    assert_screen(&pty, "Esc close");
    pty.write(ESC)?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    assert_screen_absent(&pty, "Saved main");

    open_form_of_main(&pty).await?;
    focus_row_down(&pty, "Login command", 6).await?;
    pty.write_str("mock-login --device")?;
    wait_screen(&pty, "Esc save & close", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Saved main", 10).await?;
    let login = saved_harness(&world).await?.login;
    let login = login.map(|login| (login.command, login.args));
    let expected = ("mock-login".to_owned(), vec!["--device".to_owned()]);
    assert_eq!(login, Some(expected));

    let before = saved_harness(&world).await?;
    open_form_of_main(&pty).await?;
    assert_screen_absent(&pty, "Saved main");
    focus_row_down(&pty, "Environment", 6).await?;
    pty.write(HOME)?;
    pty.write_str("nonsense, ")?;
    pty.write(ESC)?;
    wait_screen(&pty, "'nonsense' is not KEY=VALUE", 5).await?;
    assert_screen(&pty, "Esc discard");
    pty.write(ESC)?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    assert_eq!(saved_harness(&world).await?, before);

    open_form_of_main(&pty).await?;
    focus_row_down(&pty, "Login command", 6).await?;
    pty.write_str(" --quiet")?;
    pty.write(CTRL_C)?;
    wait_screen(&pty, "Type a message", 5).await?;
    wait_screen(&pty, "Saved main", 10).await?;
    let login = saved_harness(&world).await?.login;
    let arguments = login.map(|login| login.args);
    let expected = vec!["--device".to_owned(), "--quiet".to_owned()];
    assert_eq!(arguments, Some(expected));
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (1)", 5).await?;

    close_overlay_with_esc(&pty, "ACP Registry").await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn loaded_models_can_be_picked_in_the_harness_form() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut slow = pty_mock_scenario(&world.fixture_log);
    slow.open_delay_ms = 1500;
    world.seed_fake_harness("main", &slow);
    let saved_models = ["model-alpha", "model-beta", "model-orchestrator"].map(|id| SessionModel {
        id: id.to_owned(),
        name: id.to_owned(),
        description: None,
    });
    open_store(&world.data_dir)
        .await?
        .replace_harness_models("main", saved_models.to_vec())
        .await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (1)", 5).await?;

    open_form_of_main(&pty).await?;
    focus_row_down(&pty, "Load models", 7).await?;
    assert_screen(&pty, "Enter load");
    pty.write(ENTER)?;
    wait_screen(&pty, "Loading models of main", 5).await?;
    focus_row_down(&pty, "Default model", 7).await?;
    wait_screen_clear(&pty, &["Loading models"], 10).await?;
    assert_screen(&pty, "Load models  3 models");
    assert_screen(&pty, "Enter select");
    pty.write(ENTER)?;
    wait_screen(&pty, "Default model · main", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Enter select", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Configured (1)", 5).await?;

    anyhow::ensure!(focused_row_text(&pty.screen_text(), "main").is_some());
    click_text(&pty, "Del delete")?;
    wait_screen(&pty, "Delete main?", 5).await?;
    click_text(&pty, "Esc keep")?;
    wait_screen_clear(&pty, &["Delete main?"], 5).await?;
    assert_eq!(saved_harness(&world).await?.command, {
        acpc_e2e::resolve_fake_acp_bin().display().to_string()
    });

    close_overlay_with_esc(&pty, "ACP Registry").await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
