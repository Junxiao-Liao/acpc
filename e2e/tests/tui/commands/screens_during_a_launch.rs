use acpc_e2e::interactive::wait_for_file;

use super::support::*;
use tokio::net::TcpListener;

#[tokio::test]
async fn a_settings_screen_stays_open_when_the_session_has_started() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answered = world.path("answered");
    let mut scenario = generic_echo_scenario(&world);
    let gate = TcpListener::bind(("127.0.0.1", 0)).await?;
    scenario.session_new_gate = Some(gate.local_addr()?);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("the first answer"),
            Step::WriteFile {
                path: answered.display().to_string(),
                content: "answered".into(),
            },
            finish(),
        ],
    }];
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello").await?;
    wait_screen(&pty, "Connecting to main", 5).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    assert!(!answered.exists(), "the session had already started");
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    let gates = tokio::spawn(open_every_gate(gate));
    wait_for_file(&answered, 15).await?;
    press_and_wait_for_marked_row(&pty, DOWN).await?;
    assert_screen(&pty, TIERS_SCREEN);
    close_overlay_with_esc(&pty, TIERS_SCREEN).await?;
    wait_screen(&pty, "the first answer", 5).await?;
    exit_success(pty, "settings during a launch TUI").await?;
    gates.abort();
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_session_starts_while_the_model_list_is_read() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = generic_echo_scenario(&world);
    let gate = TcpListener::bind(("127.0.0.1", 0)).await?;
    scenario.session_new_gate = Some(gate.local_addr()?);
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello").await?;
    wait_screen(&pty, "Connecting to main", 5).await?;
    type_line(&pty, "/tiers").await?;
    wait_screen(&pty, TIERS_SCREEN, 5).await?;
    wait_screen_clear(&pty, &["Loading"], 6).await?;
    focus_row_down(&pty, "Model", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Lead model · main", 5).await?;
    wait_screen(&pty, "Loading models of main", 5).await?;
    let gates = tokio::spawn(open_every_gate(gate));
    wait_screen(&pty, "Alpha Fast", 10).await?;
    pty.write(ESC)?;
    close_overlay_with_esc(&pty, TIERS_SCREEN).await?;
    wait_screen(&pty, "echo(model-alpha): hello", 10).await?;
    exit_success(pty, "model list during a launch TUI").await?;
    gates.abort();
    world.assert_clean_fixture();
    Ok(())
}
