use acpc_core::{TierCandidate, TierMode};
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::tui_support::focused_row_text;

use crate::commands::support::*;

const NOTE: &str = "use for exploration";

async fn saved_notes(world: &AcpcWorld) -> anyhow::Result<Vec<Option<String>>> {
    let setup = open_store(&world.data_dir).await?.load_tier_setup().await?;
    let workers = setup.worker_candidates.into_iter();
    Ok(workers.map(|worker| worker.note).collect())
}

async fn wait_saved_note(world: &AcpcWorld, expected: Option<&str>) -> anyhow::Result<()> {
    let expected = [expected.map(str::to_owned)];
    for _ in 0..40 {
        if saved_notes(world).await? == expected {
            return Ok(());
        }
        settle(75).await;
    }
    anyhow::bail!(
        "expected {expected:?}, saved is {:?}",
        saved_notes(world).await?
    )
}

async fn open_note(pty: &PtySessionHandle) -> anyhow::Result<()> {
    type_line(pty, "/tiers").await?;
    wait_screen(pty, "Esc close", 5).await?;
    wait_screen_clear(pty, &["Loading"], 6).await?;
    focus_row_down(pty, "Note", 12).await?;
    pty.write(ENTER)?;
    wait_screen(pty, "Enter done", 3).await
}

#[tokio::test]
async fn a_note_is_typed_kept_and_undone_with_the_keyboard() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let store = open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.tier_mode = TierMode::TwoTier;
    setup.allow_automated_workers = true;
    setup.worker_candidates = vec![TierCandidate::new("worker")];
    store.save_tier_setup(setup, Vec::new(), None).await?;
    drop(store);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    open_note(&pty).await?;
    pty.write_str(NOTE)?;
    wait_screen(&pty, NOTE, 3).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "Enter edit", 3).await?;
    pty.write(ESC)?;
    wait_saved_note(&world, Some(NOTE)).await?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;

    open_note(&pty).await?;
    pty.write_str(" and more")?;
    wait_screen(&pty, "exploration and more", 3).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &["and more"], 3).await?;
    let row = focused_row_text(&pty.screen_text(), "Note").unwrap_or_default();
    assert!(row.contains(NOTE), "the note was not restored: {row}");
    pty.write(ESC)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 5).await?;
    wait_saved_note(&world, Some(NOTE)).await?;
    exit_success(pty, "candidate note TUI").await?;
    Ok(())
}
