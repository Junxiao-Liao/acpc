use super::support::*;

const RECONNECTING: &str = "remote: reconnecting";

async fn accept_one_bridge(state: Arc<BridgeState>) -> anyhow::Result<(u16, JoinHandle<()>)> {
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let port = listener.local_addr()?.port();
    let task = tokio::spawn(async move {
        if let Ok((stream, _)) = listener.accept().await {
            handle_bridge_connection(stream, state).await;
        }
    });
    Ok((port, task))
}

#[tokio::test]
async fn an_idle_screen_shows_that_the_bridge_is_reconnecting() -> anyhow::Result<()> {
    let state = Arc::new(BridgeState {
        registrations: Mutex::new(Vec::new()),
        active: AtomicIsize::new(0),
    });
    let (port, host) = accept_one_bridge(Arc::clone(&state)).await?;
    let world = AcpcWorld::new();
    seed_demo_harness(&world, &echo_scenario())?;
    let pty = PtySession::spawn(
        resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
            "--remote-control".into(),
            format!("http://127.0.0.1:{port}"),
            "--remote-control-token".into(),
            "badge-token".into(),
        ],
        &[],
        &world.workspace,
    )?;
    wait_screen(&pty, "Connected to main", 10).await?;
    wait_screen_clear(&pty, &["Connected to main"], 8).await?;
    let connected = pty.screen_text();
    ensure!(
        connected.contains("remote") && !connected.contains(RECONNECTING),
        "the connected bridge has no badge:\n{connected}"
    );

    host.abort();
    wait_screen(&pty, RECONNECTING, 5).await?;
    exit_tui(&pty).await?;
    ensure!(pty.wait_exit(8).await?.status.success());
    Ok(())
}
