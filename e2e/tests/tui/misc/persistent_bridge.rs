use std::path::Path;

use super::support::*;

pub async fn wait_bridge_registration(
    server: &BridgeServer,
    count: usize,
    timeout_secs: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while Instant::now() < deadline {
        settle(200).await;
        if server.count() >= count {
            return Ok(());
        }
    }
    anyhow::bail!("bridge registrations did not reach {count}")
}

pub async fn wait_bridge_inactive(server: &BridgeServer, timeout_secs: u64) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while Instant::now() < deadline {
        settle(200).await;
        if server.active_count() == 0 {
            return Ok(());
        }
    }
    anyhow::bail!("bridge websocket still connected")
}

pub fn spawn_bridge_tui(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn(
        resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
    )
}

pub async fn exit_bridge_tui(pty: PtySessionHandle, label: &str) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(8).await?;
    ensure!(
        outcome.status.success(),
        "{label} exited with {:?}",
        outcome.status
    );
    Ok(())
}

pub fn copy_dir_all(src: &Path, dst: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(dst)?;
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let target = dst.join(entry.file_name());
        if entry.file_type()?.is_dir() {
            copy_dir_all(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

async fn assert_bridge_settings_enabled(data_dir: &Path, origin: &str) -> anyhow::Result<()> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT bridge_origin, bridge_enabled FROM local_settings WHERE id = 1",
            (),
        )
        .await?;
    let row = rows.next().await?.context("local_settings row missing")?;
    let stored_origin: String = row.get(0)?;
    let enabled: i64 = row.get(1)?;
    ensure!(
        stored_origin == origin && enabled == 1,
        "bridge settings not persisted: {stored_origin} enabled={enabled}"
    );

    Ok(())
}

#[cfg(unix)]
fn assert_owner_only_token_file(token_path: &Path) -> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let mode = std::fs::metadata(token_path)?.permissions().mode() & 0o777;
    ensure!(
        mode == 0o600,
        "bridge token file permissions {mode:o} != 600"
    );
    Ok(())
}

#[cfg(not(unix))]
fn assert_owner_only_token_file(_token_path: &Path) -> anyhow::Result<()> {
    Ok(())
}

fn assert_bridge_token_stored_privately(data_dir: &Path, token: &str) -> anyhow::Result<()> {
    let token_path = data_dir.join("bridge_token");
    ensure!(
        token_path.exists(),
        "bridge token file missing after enable"
    );
    assert_owner_only_token_file(&token_path)?;
    let token_text = std::fs::read_to_string(&token_path)?;
    ensure!(
        token_text.contains(token),
        "bridge token file content mismatch"
    );

    Ok(())
}

async fn assert_bridge_settings_disabled(world: &AcpcWorld) -> anyhow::Result<()> {
    let snapshot = world.path("db-snapshot");
    copy_dir_all(&world.data_dir, &snapshot)?;
    let connection = acpc_e2e::db_fixtures::connect(&snapshot).await?;
    let mut rows = connection
        .query("SELECT bridge_enabled FROM local_settings WHERE id = 1", ())
        .await?;
    let row = rows.next().await?.context("local_settings row missing")?;
    let enabled: i64 = row.get(0)?;
    drop(connection);
    ensure!(
        enabled == 0,
        "bridge_enabled not cleared after disable: {enabled}"
    );

    Ok(())
}

#[tokio::test]
async fn persistent_bridge() -> anyhow::Result<()> {
    let server = BridgeServer::start().await?;
    let origin = format!("http://127.0.0.1:{}", server.port);
    let token = "pty-bridge-token";
    let world = AcpcWorld::new();
    seed_demo_harness(&world, &echo_scenario())?;

    let pty = spawn_bridge_tui(&world)?;
    settle(800).await;
    pty.write_str("/bridge")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Remote-Control Bridge", 8).await?;
    pty.write_str(&origin)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write_str(token)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(300).await;
    pty.write(ENTER)?;
    wait_bridge_registration(&server, 1, 10).await?;
    exit_bridge_tui(pty, "bridge enable TUI").await?;

    ensure!(
        server.count() == 1,
        "unexpected registrations: {:?}",
        server.registrations()
    );
    let rows = server.registrations();
    let (first_id, first_auth, first_path) = rows[0].clone();
    ensure!(
        first_auth == format!("Bearer {token}"),
        "bridge auth header wrong: {first_auth}"
    );
    ensure!(
        first_path == "/api/remote-works/connect",
        "bridge connect path wrong: {first_path}"
    );

    assert_bridge_settings_enabled(&world.data_dir, &origin).await?;
    assert_bridge_token_stored_privately(&world.data_dir, token)?;
    let pty = spawn_bridge_tui(&world)?;
    wait_bridge_registration(&server, 2, 10).await?;
    let startup_id = server.registration_ids()[1].clone();
    pty.write_str("/new")?;
    pty.write(ENTER)?;
    wait_bridge_registration(&server, 3, 10).await?;
    let ids = server.registration_ids();
    ensure!(
        ids[2] != startup_id,
        "/new attach reused the prior session: {ids:?}"
    );
    let new_id = ids[2].clone();
    settle(400).await;
    pty.write_str("/resume")?;
    pty.write(ENTER)?;
    settle(600).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_bridge_registration(&server, 4, 10).await?;
    let ids = server.registration_ids();
    ensure!(
        ids[3] != new_id,
        "/resume attach kept the /new session: {ids:?}"
    );
    ensure!(
        ids[3] == first_id || ids[3] == startup_id,
        "/resume attach registered an unexpected session: {ids:?}"
    );
    settle(300).await;
    pty.write_str("/bridge")?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Remote-Control Bridge", 8).await?;
    pty.write(UP)?;
    settle(200).await;
    pty.write(ENTER)?;
    wait_bridge_inactive(&server, 5).await?;
    exit_bridge_tui(pty, "bridge lifecycle TUI").await?;

    ensure!(
        server.count() == 4,
        "unexpected registration sequence: {:?}",
        server.registration_ids()
    );

    assert_bridge_settings_disabled(&world).await?;
    let before = server.count();
    let pty = spawn_bridge_tui(&world)?;
    settle(3000).await;
    exit_bridge_tui(pty, "disabled bridge TUI").await?;
    ensure!(
        server.count() == before,
        "bridge auto-attached even though disabled"
    );
    Ok(())
}
