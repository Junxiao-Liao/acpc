use acpc_core::TierMode;
use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::Scenario;
use acpc_e2e::pty::{PtySession, PtySessionHandle};

const ESC: &[u8] = b"\x1b[27u";
const COMPOSER: &str = "Type a message";
const TOPOLOGY: &str = "Topology & Delegation";

fn start(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &["--data-dir".into(), world.data_dir.display().to_string()],
        &[],
        &world.workspace,
        100,
        34,
    )
}

#[tokio::test]
async fn fresh_workspace_opens_connect_without_legacy_setup() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = start(&world)?;
    pty.wait_for_text("Connect a Harness", 10).await?;
    pty.wait_for_text("Not synced. Press s to fetch registry.", 5)
        .await?;
    let view = pty.screen_text();
    assert!(
        view.contains("Configured") && view.contains("ACP Registry"),
        "missing connect panes: {view}"
    );
    assert!(
        !view.contains("Quick Start") && !view.contains("/setup"),
        "legacy setup rendered: {view}"
    );
    pty.write(ESC)?;
    assert!(pty.wait_exit(5).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn connect_and_tiers_aliases_share_the_canonical_commands() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("lead", &Scenario::v1());
    world.seed_fake_harness_as("worker", &Scenario::v1(), false);
    let pty = start(&world)?;
    pty.wait_for_text(COMPOSER, 10).await?;
    pty.write_str("/")?;
    pty.wait_for_text("Connect, configure, and authenticate", 5)
        .await?;
    let view = pty.screen_text();
    assert!(view.contains("/connect") && view.contains("/tiers"));
    assert!(
        !view.contains("/setup") && !view.contains("(alias"),
        "noncanonical listing: {view}"
    );
    pty.write(ESC)?;
    pty.wait_for_text(COMPOSER, 5).await?;
    pty.write_str("/login")?;
    pty.wait_for_text("(alias /login)", 5).await?;
    assert!(
        pty.screen_text()
            .lines()
            .any(|line| line.contains("/connect") && line.contains("(alias /login)"))
    );
    pty.write_str("\t")?;
    pty.write_str("\r")?;
    pty.wait_for_text("2 client(s)", 5).await?;
    pty.write(ESC)?;
    pty.wait_for_text(COMPOSER, 5).await?;
    pty.write_str("/help\r")?;
    pty.wait_for_text("Cycle approval mode", 5).await?;
    let view = pty.screen_text();
    assert!(
        view.contains("/connect") && view.contains("/tiers") && !view.contains("/setup"),
        "help registry mismatch: {view}"
    );
    pty.write(ESC)?;
    pty.wait_for_text(COMPOSER, 5).await?;
    pty.write_str("/effort")?;
    pty.wait_for_text("(alias /effort)", 5).await?;
    pty.write_str("\r")?;
    pty.wait_for_text("1-tier (Solo)", 5).await?;
    pty.write_str("\x1b[C")?;
    pty.wait_for_text("unsaved changes", 5).await?;
    pty.write(ESC)?;
    pty.wait_for_text("Discard unsaved changes?", 5).await?;
    pty.write_str("\r")?;
    pty.wait_for_text(COMPOSER, 5).await?;
    pty.write_str("/model")?;
    pty.wait_for_text("(alias /model)", 5).await?;
    pty.write_str("\r")?;
    pty.wait_for_text("1-tier (Solo)", 5).await?;
    assert!(pty.screen_text().contains(TOPOLOGY) && !pty.screen_text().contains("unsaved changes"));
    pty.write_str("\x1b[C\x1b[Z\r")?;
    pty.wait_for_text("Saved.", 5).await?;
    pty.wait_for_text(COMPOSER, 5).await?;
    pty.write(b"\x03")?;
    pty.wait_for_text("Press Ctrl+C again to exit.", 5).await?;
    pty.write(b"\x03")?;
    assert!(pty.wait_exit(5).await?.status.success());
    let settings = open_store(&world.data_dir).await?.load_settings().await?;
    assert_eq!(settings.tier_mode, TierMode::TwoTier);
    assert_eq!(settings.worker_harness.as_deref(), Some("worker"));
    Ok(())
}
