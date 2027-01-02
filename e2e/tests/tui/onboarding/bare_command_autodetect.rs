use super::support::*;

#[tokio::test]
async fn bare_command_autodetect() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let bin_dir = world.path("bin");
    std::fs::create_dir_all(&bin_dir)?;
    install_mock_launcher(&bin_dir, "mock-subcmd")?;
    install_mock_launcher(&bin_dir, "mock-bare")?;

    let merged_path = prepend_path(&bin_dir)?;
    let scenario_json = pty_mock_scenario(&world.fixture_log).to_json();
    let pty = spawn_tui(
        &world,
        &[
            ("PATH".into(), merged_path.clone()),
            ("ACPC_FAKE_SCENARIO".into(), scenario_json),
            (
                "ACPC_FAKE_ACP_BIN".into(),
                acpc_e2e::resolve_fake_acp_bin().display().to_string(),
            ),
        ],
    )?;

    wait_screen(&pty, "+ Add custom harness", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    wait_for_marked_row(&pty, "+ Add custom harness").await?;
    add_harness_command(&pty, "mock-subcmd", "mock-subcmd").await?;
    wait_screen(&pty, "Configured (1)", 8).await?;
    focus_row_with(&pty, UP, "+ Add custom harness", 6).await?;
    add_harness_command(&pty, "mock-bare", "mock-bare").await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "autodetect TUI exited with {:?}",
        outcome.status
    );

    let mut list_command = world.command();
    list_command
        .arg("harness")
        .arg("list")
        .env("PATH", &merged_path);
    let listed = run_capture(&mut list_command, 15).await;
    assert!(listed.success(), "harness list failed: {}", listed.stderr);
    assert!(
        listed.stdout.contains("mock-subcmd\tmock-subcmd acp")
            || listed
                .stdout
                .contains("mock-subcmd\tmock-subcmd acp\t\tlead\n"),
        "missing auto-detected harness args: {}",
        listed.stdout
    );
    let bare_line = "mock-bare\tmock-bare";
    assert!(
        listed.stdout.contains(format!("{bare_line}\n").as_str())
            || listed.stdout.contains(format!("{bare_line}\t\n").as_str())
            || listed.stdout.lines().any(|line| line == bare_line),
        "missing bare fallback harness: {}",
        listed.stdout
    );
    Ok(())
}
