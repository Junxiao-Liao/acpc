use super::support::*;

#[tokio::test]
async fn bare_command_autodetect() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let bin_dir = world.path("bin");
    std::fs::create_dir_all(&bin_dir)?;
    let fake = acpc_e2e::resolve_fake_acp_bin();
    executable_script(
        &bin_dir.join("mock-subcmd"),
        &format!(
            "#!/bin/sh\nif [ \"$1\" = \"acp\" ]; then\n  exec \"{}\"\nfi\nexit 1\n",
            fake.display()
        ),
    )?;
    executable_script(
        &bin_dir.join("mock-bare"),
        &format!(
            "#!/bin/sh\nif [ \"$#\" -eq 0 ]; then\n  exec \"{}\"\nfi\nexit 1\n",
            fake.display()
        ),
    )?;

    let inherited_path = std::env::var("PATH").unwrap_or_default();
    let merged_path = format!("{}:{inherited_path}", bin_dir.display());
    let scenario_json = pty_mock_scenario(&world.fixture_log).to_json();
    let pty = spawn_tui(
        &world,
        &[
            ("PATH".into(), merged_path.clone()),
            ("ACPC_FAKE_SCENARIO".into(), scenario_json),
        ],
    )?;

    wait_screen(&pty, "+ Add custom harness", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    settle(400).await;
    add_harness_command(&pty, "mock-subcmd", "mock-subcmd").await?;
    for _ in 0..6 {
        pty.write(UP)?;
        settle(80).await;
    }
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
                .contains("mock-subcmd (default)\tmock-subcmd acp"),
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
