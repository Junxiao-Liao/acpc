use super::support::*;

pub fn mock_login_command() -> PathBuf {
    acpc_e2e::target_binary("mock_login")
}

pub fn tail_chars(text: &str, count: usize) -> String {
    let skip = text.chars().count().saturating_sub(count);
    text.chars().skip(skip).collect()
}

#[tokio::test]
async fn a_small_terminal_keeps_the_login_code_beside_a_long_address() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    let login_command = mock_login_command();
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, Some(&login_command))?;
    let pty = spawn_sized_tui(&world, 60, 16)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    acpc_e2e::tui_support::focus_row_down(&pty, "main  ", 4).await?;
    pty.write_str("l")?;
    wait_screen(&pty, "ABCD-1234", 5).await?;
    assert_screen(&pty, "https://auth.example.invalid/device?state=0123456789");
    assert_screen(&pty, "more rows need a taller window");
    assert_screen(&pty, "Esc cancel");
    wait_screen(&pty, "Logged in", 6).await?;
    assert_screen(&pty, "Esc close");
    close_overlay_with_esc(&pty, "Logged in").await?;
    close_overlay_with_esc(&pty, "Configured").await?;
    exit_success(pty, "small login TUI").await?;
    Ok(())
}

#[tokio::test]
async fn leaving_a_running_login_ends_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let login = world
        .seed_waiting_login("main", &generic_echo_scenario(&world))
        .await;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    acpc_e2e::tui_support::focus_row_down(&pty, "● main", 4).await?;
    pty.write_str("l")?;
    wait_screen(&pty, "Esc cancel", 5).await?;
    let process = login.take_process_id().await?;
    close_overlay_with_esc(&pty, "Esc cancel").await?;
    anyhow::ensure!(
        acpc_e2e::process::wait_for_pid_exit(process, 5).await,
        "the login command still runs"
    );
    close_overlay_with_esc(&pty, "Configured").await?;
    exit_success(pty, "cancelled login TUI").await?;
    Ok(())
}

#[tokio::test]
async fn a_login_goes_on_when_connect_is_closed_and_tells_how_it_ended() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let login = world
        .seed_waiting_login("main", &generic_echo_scenario(&world))
        .await;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured (1)", 5).await?;
    acpc_e2e::tui_support::focus_row_down(&pty, "● main", 4).await?;
    pty.write_str("l")?;
    wait_screen(&pty, "ABCD-1234", 5).await?;
    pty.write(acpc_e2e::tui_support::CTRL_C)?;
    wait_screen(&pty, "Type a message", 5).await?;
    login.refuse("error: the account is locked")?;
    wait_screen(&pty, "Login failed: error: the account is locked", 5).await?;
    exit_success(pty, "login behind a closed screen").await?;
    Ok(())
}

#[tokio::test]
async fn connect_login_flow() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    let login_command = mock_login_command();
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, Some(&login_command))?;
    seed_fake_harness_with_options(&world, "lead", &scenario, false, false, None)?;
    seed_fake_harness_with_options(&world, "worker", &scenario, false, true, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen(&pty, "Configured (3)", 5).await?;
    settle(300).await;
    for _ in 0..3 {
        pty.write(DOWN)?;
        settle(100).await;
    }
    pty.write_str("l")?;
    wait_screen(&pty, "ABCD-1234", 5).await?;
    assert_screen(&pty, "https://auth.example.invalid/device?state=0123456789");
    assert_screen(&pty, "&end=yes");
    assert_screen_absent(&pty, "and enter code");
    wait_screen(&pty, "Logged in", 6).await?;
    pty.write(ESC)?;
    settle(300).await;
    pty.write(ESC)?;
    settle(300).await;
    let outcome = exit_success(pty, "connect login TUI").await?;
    let output = plain_text(&outcome.output);
    anyhow::ensure!(
        output.contains("https://auth.example.invalid/device") && output.contains("ABCD-1234"),
        "device flow details never rendered in the login view: {}",
        tail_chars(&output, 600)
    );
    world.assert_clean_fixture();
    Ok(())
}
