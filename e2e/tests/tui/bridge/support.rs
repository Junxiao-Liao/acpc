use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::FakeVersion;
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::resolve_acpc_bin;
use acpc_e2e::tui_support::{ENTER, wait_screen};
use anyhow::Context;

pub const BRIDGE_SCREEN: &str = "Remote-Control Bridge";

pub fn seeded_world() -> AcpcWorld {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &standard_scenario(&world, FakeVersion::V2));
    world
}

pub fn spawn_tui(world: &AcpcWorld, extra: &[&str]) -> anyhow::Result<PtySessionHandle> {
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

pub async fn open_bridge_screen(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, "Type a message", 10).await?;
    pty.write_str("/bridge")?;
    pty.write(ENTER)?;
    wait_screen(pty, BRIDGE_SCREEN, 8).await
}
