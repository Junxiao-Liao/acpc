use std::time::Duration;

use acpc_e2e::bridge_host::FakeBridgeHost;
use acpc_e2e::interactive::InteractiveRun;
use acpc_e2e::tui_support::{
    ENTER, ESC, RIGHT, exit_tui, wait_screen, wait_screen_clear, wait_until_screen,
};
use acpc_e2e::waiting::LONGEST_WAIT;
use anyhow::ensure;
use serde_json::json;
use tokio::io::AsyncReadExt;
use tokio::time::timeout;

use super::support::{open_bridge_screen, seeded_world, spawn_tui};

const CONNECTING: &str = "remote: connecting";
const CANNOT_CONNECT: &str = "remote: cannot connect";
const RECONNECTING: &str = "remote: reconnecting";
const LONGER_THAN_UNTIL_A_RECONNECTION: Duration = Duration::from_secs(3);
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
    wait_until_screen(&pty, "the reason of the failed connection", |screen| {
        screen.contains(CANNOT_CONNECT) && screen.contains("no answer within 10 seconds")
    })
    .await?;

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
    wait_screen(&pty, "y sign out · n/Esc cancel", 5).await?;
    pty.write(b"y")?;
    wait_screen_clear(&pty, &[CONNECTING], 5).await?;
    let mut request = Vec::new();
    timeout(LONGEST_WAIT, silent.read_to_end(&mut request)).await??;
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
    wait_screen(&pty, "y sign out · n/Esc cancel", 5).await?;
    pty.write(ENTER)?;
    pty.write(b"n")?;
    wait_screen_clear(&pty, &["y sign out"], 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "y sign out · n/Esc cancel", 5).await?;
    pty.write(b"y")?;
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
    ensure!(
        timeout(LONGER_THAN_UNTIL_A_RECONNECTION, host.accept_silently())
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

#[tokio::test]
async fn bridge_back_navigation_and_sign_out_confirmation() -> anyhow::Result<()> {
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    let pty = spawn_tui(
        &world,
        &[
            "--remote-control",
            &host.origin,
            "--remote-control-token",
            "confirm-token",
        ],
    )?;
    let _work = host.register_work().await?;
    open_bridge_screen(&pty).await?;
    wait_screen(&pty, "Remote control · connected", 8).await?;
    wait_screen(&pty, "Copy link", 5).await?;
    wait_screen(&pty, "Disconnect", 5).await?;
    wait_screen(&pty, "Other account", 5).await?;
    wait_screen(&pty, "Sign out", 5).await?;

    for key in [RIGHT, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(&pty, "[Back]", 5).await?;
    wait_screen(&pty, "Esc back", 5).await?;
    pty.write_str("edited")?;
    wait_screen(&pty, "edited", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "This session", 5).await?;
    wait_screen(&pty, &host.origin, 5).await?;
    assert!(
        !pty.screen_text().contains("edited"),
        "unsaved host edit leaked back into saved sign-in:\n{}",
        pty.screen_text()
    );

    for key in [RIGHT, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(&pty, "Use a token", 5).await?;
    for key in [
        acpc_e2e::tui_support::DOWN,
        acpc_e2e::tui_support::DOWN,
        acpc_e2e::tui_support::DOWN,
        ENTER,
    ] {
        pty.write(key)?;
    }
    wait_screen(&pty, "Use a password", 5).await?;
    wait_screen(&pty, "[Back]", 5).await?;
    for key in [acpc_e2e::tui_support::DOWN, RIGHT, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(&pty, "Remote control · connected", 5).await?;

    for key in [RIGHT, RIGHT, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(
        &pty,
        "Sign out and remove the saved token from this computer?",
        5,
    )
    .await?;
    wait_screen(&pty, "y sign out · n/Esc cancel", 5).await?;
    pty.write(ENTER)?;
    pty.write(b"n")?;
    wait_screen_clear(&pty, &["y sign out"], 5).await?;
    wait_screen(&pty, "Other account", 5).await?;

    pty.write(ENTER)?;
    wait_screen(&pty, "y sign out · n/Esc cancel", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["y sign out"], 5).await?;
    wait_screen(&pty, "Other account", 5).await?;

    pty.write(ENTER)?;
    wait_screen(&pty, "y sign out · n/Esc cancel", 5).await?;
    pty.write(b"y")?;
    wait_screen(&pty, "Signed out", 5).await?;
    exit_tui(&pty).await?;
    ensure!(pty.wait_exit(8).await?.status.success());
    Ok(())
}
