use std::time::Duration;

use acpc_e2e::bridge_host::FakeBridgeHost;
use acpc_e2e::interactive::InteractiveRun;
use acpc_e2e::tui_support::{ENTER, ESC, RIGHT, exit_tui, settle, wait_screen, wait_screen_clear};
use anyhow::ensure;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::time::timeout;

use super::support::{open_bridge_screen, seeded_world, spawn_tui};

const CONNECTING: &str = "remote: connecting";
const CANNOT_CONNECT: &str = "remote: cannot connect";
const RECONNECTING: &str = "remote: reconnecting";
const CLOSED: &str = "remote: stopped by server";

#[tokio::test]
async fn a_silent_bridge_host_does_not_block_the_screen() -> anyhow::Result<()> {
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    let pty = spawn_tui(
        &world,
        &[
            "--remote-control",
            &host.origin,
            "--remote-control-token",
            "slow-token",
        ],
    )?;
    let _silent = host.accept_silently().await?;
    wait_screen(&pty, CONNECTING, 5).await?;
    pty.write_str("typed while connecting")?;
    wait_screen(&pty, "typed while connecting", 3).await?;
    wait_screen(&pty, CANNOT_CONNECT, 15).await?;
    wait_screen(&pty, "no answer within 10 seconds", 3).await?;

    let work = host.register_work().await?;
    wait_screen_clear(&pty, &[CANNOT_CONNECT], 5).await?;
    drop(work);
    wait_screen(&pty, RECONNECTING, 5).await?;
    let _again = host.register_work().await?;
    wait_screen_clear(&pty, &[RECONNECTING], 5).await?;
    exit_tui(&pty).await?;
    ensure!(pty.wait_exit(8).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn disabling_the_bridge_stops_a_connection_attempt() -> anyhow::Result<()> {
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    let pty = spawn_tui(
        &world,
        &[
            "--remote-control",
            &host.origin,
            "--remote-control-token",
            "slow-token",
        ],
    )?;
    let mut silent = host.accept_silently().await?;
    wait_screen(&pty, CONNECTING, 5).await?;
    open_bridge_screen(&pty).await?;
    for key in [RIGHT, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen_clear(&pty, &[CONNECTING], 5).await?;
    let mut request = Vec::new();
    timeout(Duration::from_secs(5), silent.read_to_end(&mut request)).await??;
    exit_tui(&pty).await?;
    ensure!(pty.wait_exit(8).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn disabling_the_bridge_while_it_registers_leaves_no_work_on_the_host() -> anyhow::Result<()>
{
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    let pty = spawn_tui(
        &world,
        &[
            "--remote-control",
            &host.origin,
            "--remote-control-token",
            "slow-token",
        ],
    )?;
    let mut work = host.receive_registration().await?;
    wait_screen(&pty, CONNECTING, 5).await?;
    open_bridge_screen(&pty).await?;
    for key in [RIGHT, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(&pty, "Signed out", 5).await?;
    work.confirm_registration().await?;
    work.wait_unregistered().await?;
    exit_tui(&pty).await?;
    ensure!(pty.wait_exit(8).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn quitting_takes_the_session_off_the_host() -> anyhow::Result<()> {
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    let pty = spawn_tui(
        &world,
        &[
            "--remote-control",
            &host.origin,
            "--remote-control-token",
            "quit-token",
        ],
    )?;
    let work = host.register_work().await?;
    let (exited, unregistered) = tokio::join!(exit_tui(&pty), work.wait_unregistered());
    exited?;
    unregistered?;
    ensure!(pty.wait_exit(8).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn a_bridge_closed_by_the_host_stays_closed() -> anyhow::Result<()> {
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    let pty = spawn_tui(
        &world,
        &[
            "--remote-control",
            &host.origin,
            "--remote-control-token",
            "close-token",
        ],
    )?;
    let mut work = host.register_work().await?;
    work.send(json!({"type":"close"})).await?;
    wait_screen(&pty, CLOSED, 5).await?;
    settle(2_500).await;
    ensure!(
        timeout(Duration::from_millis(100), host.accept_silently())
            .await
            .is_err(),
        "a closed bridge connected again"
    );
    open_bridge_screen(&pty).await?;
    wait_screen(&pty, "Remote control · stopped by server", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["Remote control · "], 5).await?;
    exit_tui(&pty).await?;
    ensure!(pty.wait_exit(8).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn a_session_the_host_does_not_accept_is_never_called_connected() -> anyhow::Result<()> {
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--remote-control", &host.origin])
        .args(["--remote-control-token", "refused-token"]);
    let mut run = InteractiveRun::spawn(command)?;
    for _ in 0..3 {
        let work = host.receive_registration().await?;
        work.refuse("work identifier unavailable").await?;
    }
    let work = host.register_work().await?;
    run.wait_stderr_count("Remote control: connected", 1, 5)
        .await?;
    let shown = run.stderr_text();
    ensure!(!shown.contains("Remote control: reconnecting"), "{shown}");
    ensure!(
        shown
            .matches("the server did not accept this session: work identifier unavailable")
            .count()
            == 1,
        "{shown}"
    );
    run.close_stdin();
    ensure!(run.wait_exit(10).await? == Some(0), "{}", run.stderr_text());
    drop(work);
    Ok(())
}
