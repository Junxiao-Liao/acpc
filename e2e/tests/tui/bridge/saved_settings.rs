use std::path::Path;

use acpc_e2e::bridge_host::FakeBridgeHost;
use acpc_e2e::db_fixtures;
use acpc_e2e::tui_support::{
    ENTER, ESC, RIGHT, exit_tui, type_bridge_token, wait_screen, wait_screen_clear,
};

use super::support::{BRIDGE_SCREEN, open_bridge_screen, seeded_world, spawn_tui};

const UNREADABLE: &str = "The remote control settings could not be read";

async fn execute(data_dir: &Path, sql: &str) -> anyhow::Result<()> {
    db_fixtures::connect(data_dir)
        .await?
        .execute(sql, ())
        .await?;
    Ok(())
}

#[tokio::test]
async fn unreadable_settings_survive_the_bridge_screen() -> anyhow::Result<()> {
    let world = seeded_world();
    execute(
        &world.data_dir,
        "UPDATE local_settings SET theme = 'light', bridge_enabled = 1",
    )
    .await?;
    let pty = spawn_tui(&world, &[])?;
    open_bridge_screen(&pty).await?;
    execute(
        &world.data_dir,
        "UPDATE local_settings SET tier_mode = 'from-a-newer-version'",
    )
    .await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[BRIDGE_SCREEN], 8).await?;

    pty.write_str("/remote-control")?;
    pty.write(ENTER)?;
    wait_screen(&pty, BRIDGE_SCREEN, 8).await?;
    wait_screen(&pty, UNREADABLE, 8).await?;
    type_bridge_token(&pty, "https://acpc.example.invalid", "settings-token").await?;
    wait_screen(&pty, UNREADABLE, 8).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[BRIDGE_SCREEN], 8).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());

    let kept = db_fixtures::scalar_count(
        &world.data_dir,
        "SELECT COUNT(*) FROM local_settings WHERE theme = 'light' AND bridge_enabled = 1 \
         AND bridge_origin IS NULL AND tier_mode = 'from-a-newer-version'",
    )
    .await?;
    assert_eq!(kept, 1, "the unreadable settings were overwritten");
    Ok(())
}

#[tokio::test]
async fn a_token_that_cannot_be_deleted_is_reported() -> anyhow::Result<()> {
    let world = seeded_world();
    let host = FakeBridgeHost::bind().await?;
    std::fs::create_dir_all(world.data_dir.join("bridge_token").join("in-the-way"))?;
    let pty = spawn_tui(
        &world,
        &[
            "--remote-control",
            &host.origin,
            "--remote-control-token",
            "given-token",
        ],
    )?;
    let work = host.register_work().await?;
    open_bridge_screen(&pty).await?;
    for key in [RIGHT, RIGHT, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(&pty, "y sign out · n/Esc cancel", 8).await?;
    pty.write(b"y")?;
    wait_screen(&pty, "The saved token is still on this computer", 8).await?;
    work.wait_closed().await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    Ok(())
}
