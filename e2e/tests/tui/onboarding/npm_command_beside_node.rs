use super::support::*;

#[tokio::test]
async fn npm_command_beside_linked_node_needs_no_path() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let node_folder = world.path("node-install");
    let linked_folder = world.path("bin");
    std::fs::create_dir_all(&node_folder)?;
    std::fs::create_dir_all(&linked_folder)?;
    install_mock_launcher(&node_folder, "node")?;
    install_mock_launcher(&node_folder, "mock-bare")?;
    std::os::unix::fs::symlink(node_folder.join("node"), linked_folder.join("node"))?;

    let pty = spawn_tui(
        &world,
        &[
            ("PATH".into(), prepend_path(&linked_folder)?),
            (
                "ACPC_FAKE_SCENARIO".into(),
                pty_mock_scenario(&world.fixture_log).to_json(),
            ),
            (
                "ACPC_FAKE_ACP_BIN".into(),
                acpc_e2e::resolve_fake_acp_bin().display().to_string(),
            ),
        ],
    )?;
    wait_screen(&pty, "+ Add custom harness", 5).await?;
    wait_screen_clear(&pty, &["Loading"], 5).await?;
    wait_for_marked_row(&pty, "+ Add custom harness").await?;
    add_harness_command(&pty, "mock-bare", "mock-bare").await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    assert!(
        outcome.status.success(),
        "TUI exited with {:?}",
        outcome.status
    );

    let listed = run_capture(world.command().args(["harness", "list"]), 15).await;
    assert!(listed.success(), "harness list failed: {}", listed.stderr);
    assert!(
        listed.stdout.contains("mock-bare\tmock-bare"),
        "harness beside node was not saved by name: {}",
        listed.stdout
    );
    Ok(())
}
