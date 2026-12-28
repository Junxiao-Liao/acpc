use super::support::*;

pub fn registry_payload() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": "1.0.0",
        "agents": [
            {"id": "broken-agent", "distribution": 7},
            {"name": "Nobody"},
            {"id": "two words", "name": "Two Words"},
            {
                "id": "local-agent",
                "name": "Local Mock ACP",
                "version": "0.1.0",
                "description": "Local PATH binary agent",
                "distribution": {
                    "binary": {
                        "linux-x86_64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                        "linux-aarch64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                        "darwin-aarch64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                        "windows-x86_64": {"cmd": "./mock-local-acp", "args": ["acp"]},
                    }
                },
            },
            {
                "id": "npx-agent",
                "name": "NPX Mock ACP",
                "version": "0.2.0",
                "description": "NPX runner agent",
                "distribution": {
                    "npx": {"package": "@example/mock-npx-acp@0.2.0", "args": ["--acp"]}
                },
            },
            {
                "id": "missing-agent",
                "name": "Missing Binary Agent",
                "version": "0.3.0",
                "description": "Binary not on PATH",
                "website": "https://example.invalid/missing",
                "distribution": {
                    "binary": {
                        "linux-x86_64": {"cmd": "./nonexistent-acp-bin", "args": ["acp"]}
                    }
                },
            },
        ],
    }))
    .expect("registry payload json")
}

async fn assert_sync_resolves_launchers(world: &AcpcWorld, merged_path: &str, registry_url: &str) {
    let mut sync_command = world.command();
    sync_command
        .arg("harness")
        .arg("sync")
        .env("PATH", merged_path)
        .env("ACPC_ACP_REGISTRY_URL", registry_url);
    let synced = run_capture(&mut sync_command, 15).await;
    assert!(synced.success(), "harness sync failed: {}", synced.stderr);
    assert!(
        synced.stderr.contains("3 agents in the registry"),
        "unexpected sync output: {}",
        synced.stderr
    );
    assert!(
        synced.stdout.contains("local-agent\tinstalled\t"),
        "missing PATH resolution: {}",
        synced.stdout
    );
    assert!(
        synced.stdout.contains("npx-agent\truns with npx\t")
            || synced.stdout.contains("npx-agent\tneeds npx\t"),
        "missing npx resolution: {}",
        synced.stdout
    );
}

async fn assert_package_install_needs_consent(world: &AcpcWorld, merged_path: &str) {
    let mut install_denied_command = world.command();
    install_denied_command
        .arg("harness")
        .arg("install")
        .arg("npx-agent")
        .env("PATH", merged_path);
    let install_denied = run_capture(&mut install_denied_command, 15).await;
    assert!(
        !install_denied.success(),
        "npx install should require --consent-runner"
    );
    assert!(
        install_denied.stderr.contains("--consent-runner"),
        "missing consent error: {}",
        install_denied.stderr
    );

    let mut install_consented_command = world.command();
    install_consented_command
        .arg("harness")
        .arg("install")
        .arg("npx-agent")
        .arg("--consent-runner")
        .env("PATH", merged_path);
    let install_consented = run_capture(&mut install_consented_command, 15).await;
    assert!(
        install_consented.success(),
        "consented npx install failed: {}",
        install_consented.stderr
    );
}

#[tokio::test]
async fn registry_sync_consent_and_probe() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let bin_dir = world.path("bin");
    std::fs::create_dir_all(&bin_dir)?;
    install_mock_launcher(&bin_dir, "mock-local-acp")?;

    let server =
        StaticHttpServer::start(vec![("/registry.json".into(), registry_payload())]).await?;

    let merged_path = prepend_path(&bin_dir)?;
    let registry_url = format!("{}/registry.json", server.url);

    assert_sync_resolves_launchers(&world, &merged_path, &registry_url).await;
    let mut catalog_command = world.command();
    catalog_command
        .arg("harness")
        .arg("catalog")
        .env("PATH", &merged_path);
    let catalog = run_capture(&mut catalog_command, 15).await;
    assert!(
        catalog.success(),
        "offline catalog failed: {}",
        catalog.stderr
    );
    assert!(
        catalog.stdout.contains("local-agent\tinstalled\t"),
        "offline cache missing entry: {}",
        catalog.stdout
    );

    let mut install_local_command = world.command();
    install_local_command
        .arg("harness")
        .arg("install")
        .arg("local-agent")
        .env("PATH", &merged_path);
    let install_local = run_capture(&mut install_local_command, 15).await;
    assert!(
        install_local.success(),
        "local install failed: {}",
        install_local.stderr
    );

    assert_package_install_needs_consent(&world, &merged_path).await;
    world.seed_fake_harness_as(
        "probe-target",
        &pty_mock_scenario(&world.fixture_log),
        false,
    );
    let mut probe_command = world.command();
    probe_command
        .arg("--cwd")
        .arg(&world.workspace)
        .arg("harness")
        .arg("test")
        .arg("probe-target");
    let probe = run_capture(&mut probe_command, 15).await;
    assert!(probe.success(), "harness test failed: {}", probe.stderr);
    assert!(
        probe.stdout.contains("ACP v2") && probe.stdout.contains("pty-mock 0"),
        "unexpected probe output: {}",
        probe.stdout
    );
    Ok(())
}

#[tokio::test]
async fn an_agent_is_searched_and_added_without_leaving_the_search() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let bin_dir = world.path("bin");
    std::fs::create_dir_all(&bin_dir)?;
    install_mock_launcher(&bin_dir, "mock-local-acp")?;
    let merged_path = prepend_path(&bin_dir)?;
    let server =
        StaticHttpServer::start(vec![("/registry.json".into(), registry_payload())]).await?;
    let registry_url = format!("{}/registry.json", server.url);
    assert_sync_resolves_launchers(&world, &merged_path, &registry_url).await;

    let pty = spawn_tui(&world, &[("PATH".into(), merged_path)])?;
    wait_screen(&pty, "ACP Registry (3)", 10).await?;
    pty.write_str("/")?;
    wait_screen(&pty, "Search   name or description", 5).await?;
    pty.write_str("mock")?;
    wait_screen(&pty, "Search  mock", 5).await?;
    wait_screen_clear(&pty, &["missing-agent"], 5).await?;
    focus_row_down(&pty, "npx-agent", 3).await?;
    pty.write(UP)?;
    wait_screen(&pty, "▸ local-agent", 5).await?;
    assert_screen(&pty, "Enter add · Esc clear search");
    pty.write(ENTER)?;
    wait_screen(&pty, "Saved local-agent", 10).await?;
    let command = format!("mock-local-acp{} acp", std::env::consts::EXE_SUFFIX);
    wait_screen(&pty, &command, 5).await?;
    exit_tui(&pty).await?;
    pty.wait_exit(10).await?;
    Ok(())
}
