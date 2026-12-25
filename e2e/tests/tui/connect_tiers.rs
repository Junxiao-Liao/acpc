use acpc_core::{TierCandidate, TierMode};
use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::Scenario;
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use acpc_e2e::tui_support::wait_screen_clear;

const ESC: &[u8] = b"\x1b[27u";
const BACKSPACE: &[u8] = b"\x7f";
const COMPOSER: &str = "Type a message";
const TIERS_SCREEN: &str = "1-tier";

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

async fn wait_compact_alias(
    pty: &PtySessionHandle,
    canonical: &str,
    alias: &str,
) -> anyhow::Result<()> {
    for _ in 0..50 {
        let screen = pty.screen_text();
        if screen.lines().any(|line| {
            let row = line
                .trim_start()
                .trim_start_matches('│')
                .trim()
                .trim_start_matches('▸')
                .trim();
            row.starts_with(canonical) && row.contains(alias) && !row.contains("(alias")
        }) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    anyhow::bail!(
        "compact alias row {canonical}/{alias} missing:\n{}",
        pty.screen_text()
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
    wait_screen_clear(&pty, &["Connect, configure, and authenticate"], 5).await?;
    pty.write(BACKSPACE)?;
    pty.wait_for_text(COMPOSER, 5).await?;
    pty.write_str("/login")?;
    wait_compact_alias(&pty, "/connect", "/login").await?;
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
    wait_compact_alias(&pty, "/tiers", "/effort").await?;
    pty.write_str("\r")?;
    pty.wait_for_text("1-tier (Solo)", 5).await?;
    pty.write_str("\x1b[C")?;
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let editing = pty.screen_text();
    assert!(
        editing.contains("Worker") && !editing.contains("Discard unsaved changes?"),
        "redesigned tier editing chrome mismatch: {editing}"
    );
    assert!(
        !editing.contains("[Save]") && !editing.lines().any(|line| line.trim() == "Save"),
        "explicit save control rendered: {editing}"
    );
    pty.write(ESC)?;
    pty.wait_for_text(COMPOSER, 5).await?;
    assert!(
        !pty.screen_text().contains("Discard unsaved changes?"),
        "Esc demanded a discard decision:\n{}",
        pty.screen_text()
    );
    let mut applied = false;
    for _ in 0..30 {
        let settings = open_store(&world.data_dir).await?.load_settings().await?;
        if settings.tier_mode == TierMode::TwoTier
            && settings.worker_candidates == [TierCandidate::new("worker")]
        {
            applied = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }
    assert!(applied, "Esc did not persist and apply the tier edit");
    pty.write_str("/model")?;
    wait_compact_alias(&pty, "/tiers", "/model").await?;
    pty.write_str("\r")?;
    pty.wait_for_text(TIERS_SCREEN, 5).await?;
    let reopened = pty.screen_text();
    assert!(
        !reopened.contains("Discard unsaved changes?") && !reopened.contains("[Save]"),
        "obsolete tiers chrome after alias reopen: {reopened}"
    );
    pty.write(ESC)?;
    pty.wait_for_text(COMPOSER, 5).await?;
    pty.write(b"\x03")?;
    pty.wait_for_text("Press Ctrl+C again to exit.", 5).await?;
    pty.write(b"\x03")?;
    assert!(pty.wait_exit(5).await?.status.success());
    let settings = open_store(&world.data_dir).await?.load_settings().await?;
    assert_eq!(settings.tier_mode, TierMode::TwoTier);
    assert_eq!(settings.worker_candidates, [TierCandidate::new("worker")]);
    Ok(())
}
