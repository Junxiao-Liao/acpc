use std::path::Path;

use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::bridge_host::FakeBridgeHost;
use acpc_e2e::fake_acp_spec::FakeVersion;
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::tui_support::{DOWN, ENTER, RIGHT, UP, exit_tui, wait_screen, wait_screen_clear};
use acpc_e2e::{db_fixtures, resolve_acpc_bin};
use anyhow::Context;

const TITLE: &str = "Remote-Control Bridge";
const UNREADABLE: &str = "Bridge settings could not be read";

fn seeded_world() -> AcpcWorld {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &standard_scenario(&world, FakeVersion::V2));
    world
}

fn spawn_tui(world: &AcpcWorld, extra: &[&str]) -> anyhow::Result<PtySessionHandle> {
    let mut arguments = vec![
        "--cwd".to_owned(),
        world.workspace.display().to_string(),
        "--data-dir".to_owned(),
        world.data_dir.display().to_string(),
    ];
    arguments.extend(extra.iter().map(|argument| (*argument).to_owned()));
    PtySession::spawn(
        resolve_acpc_bin().to_str().context("UTF-8 binary")?,
        &arguments,
        &[],
        &world.workspace,
    )
}

async fn open_bridge_screen(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, "Type a message", 10).await?;
    pty.write_str("/bridge")?;
    pty.write(ENTER)?;
    wait_screen(pty, TITLE, 8).await
}

async fn execute(data_dir: &Path, sql: &str) -> anyhow::Result<()> {
    db_fixtures::connect(data_dir)
        .await?
        .execute(sql, ())
        .await?;
    Ok(())
}

async fn count_in_copy(world: &AcpcWorld, copy: &str, sql: &str) -> anyhow::Result<i64> {
    let target = world.path(copy);
    std::fs::create_dir_all(&target)?;
    for entry in std::fs::read_dir(&world.data_dir)? {
        let entry = entry?;
        if entry.file_type()?.is_file() {
            std::fs::copy(entry.path(), target.join(entry.file_name()))?;
        }
    }
    db_fixtures::scalar_count(&target, sql).await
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
    pty.write(UP)?;
    pty.write(ENTER)?;
    wait_screen(&pty, UNREADABLE, 8).await?;

    pty.write_str("/bridge")?;
    pty.write(ENTER)?;
    wait_screen(&pty, TITLE, 8).await?;
    wait_screen(&pty, UNREADABLE, 8).await?;
    pty.write_str("https://acpc.example.invalid")?;
    pty.write(DOWN)?;
    pty.write_str("settings-token")?;
    pty.write(DOWN)?;
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &[TITLE], 8).await?;
    wait_screen(&pty, UNREADABLE, 8).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());

    let kept = count_in_copy(
        &world,
        "copy",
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
            "--bridge-host",
            &host.origin,
            "--bridge-token",
            "given-token",
        ],
    )?;
    let work = host.register_work().await?;
    open_bridge_screen(&pty).await?;
    for key in [DOWN, DOWN, RIGHT, ENTER] {
        pty.write(key)?;
    }
    wait_screen(&pty, "The saved bridge token is still on this computer", 8).await?;
    work.wait_closed().await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(8).await?.status.success());
    Ok(())
}
