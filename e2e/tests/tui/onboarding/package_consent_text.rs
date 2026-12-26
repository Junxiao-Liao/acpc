use super::support::*;

const RUNNER_TEXT: [&str; 4] = [
    "Add NPX Mock ACP",
    "npx downloads and runs the package",
    "@example/a-package-with-a-rather-long-name-for-acp@0.2.0",
    "--config=/etc/acp/one-more-long-argument.json",
];

fn registry() -> Vec<u8> {
    serde_json::to_vec(&json!({
        "version": "1.0.0",
        "agents": [{
            "id": "npx-agent",
            "name": "NPX Mock ACP",
            "version": "0.2.0",
            "description": "NPX runner agent",
            "distribution": {
                "npx": {
                    "package": "@example/a-package-with-a-rather-long-name-for-acp@0.2.0",
                    "args": ["--acp", "--config=/etc/acp/one-more-long-argument.json"],
                }
            },
        }],
    }))
    .expect("registry json")
}

#[tokio::test]
async fn a_narrow_terminal_shows_the_whole_command_before_a_package_is_added() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let server = StaticHttpServer::start(vec![("/registry.json".into(), registry())]).await?;
    let mut sync = world.command();
    sync.args(["harness", "sync"]).env(
        "ACPC_ACP_REGISTRY_URL",
        format!("{}/registry.json", server.url),
    );
    let synced = run_capture(&mut sync, 15).await;
    assert!(synced.success(), "{}", synced.stderr);
    world.seed_fake_harness("main", &Scenario::v2());
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &["--data-dir".into(), world.data_dir.display().to_string()],
        &[],
        &world.workspace,
        60,
        20,
    )?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "npx-agent", 5).await?;
    pty.write(RIGHT)?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "Enter add · Esc cancel", 5).await?;
    for needle in RUNNER_TEXT {
        assert_screen(&pty, needle);
    }
    pty.write_str("n")?;
    wait_screen_clear(&pty, &["Esc cancel"], 5).await?;
    close_overlay_with_esc(&pty, "ACP Registry").await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
