use super::support::*;

pub fn write_mock_login(world: &AcpcWorld) -> anyhow::Result<PathBuf> {
    let path = world.path("mock-login");
    std::fs::write(
        &path,
        "#!/bin/sh\nprintf '%s\\n' 'Visit https://auth.example.invalid/device and enter code: ABCD-1234'\nsleep 1\nprintf '%s\\n' 'Authorized'\n",
    )?;
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))?;
    Ok(path)
}

pub fn tail_chars(text: &str, count: usize) -> String {
    let skip = text.chars().count().saturating_sub(count);
    text.chars().skip(skip).collect()
}

#[tokio::test]
async fn connect_login_flow() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = generic_echo_scenario(&world);
    let login_command = write_mock_login(&world)?;
    seed_fake_harness_with_options(&world, "main", &scenario, true, false, Some(&login_command))?;
    seed_fake_harness_with_options(&world, "lead", &scenario, false, false, None)?;
    seed_fake_harness_with_options(&world, "worker", &scenario, false, true, None)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "/connect").await?;
    wait_screen(&pty, "Configured", 5).await?;
    wait_screen(&pty, "3 client(s)", 5).await?;
    settle(300).await;
    for _ in 0..3 {
        pty.write(DOWN)?;
        settle(100).await;
    }
    pty.write_str("l")?;
    wait_screen(&pty, "ABCD-1234", 5).await?;
    wait_screen(&pty, "Harness login completed", 6).await?;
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
