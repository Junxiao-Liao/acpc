use std::time::{Duration, Instant};

use super::support::*;

const ESCAPE_AGAIN: &str = "Esc again opens the tree";
const SHORTEST_OFFER: Duration = Duration::from_millis(2_500);
const NARROWER: u16 = 110;

async fn assert_two_escapes_offer_no_tree(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(ESC)?;
    pty.write(ESC)?;
    pty.resize(NARROWER, 36)?;
    wait_until_screen(pty, "the narrower screen", |screen| {
        let whole_row = "─".repeat(NARROWER.into());
        screen.lines().any(|line| line.trim_end() == whole_row)
    })
    .await?;
    assert_screen_absent(pty, TREE);
    assert_screen_absent(pty, ESCAPE_AGAIN);
    Ok(())
}

#[tokio::test]
async fn escape_twice_on_an_empty_message_opens_the_tree() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    echo_harness(&world);
    branching_conversation(&world).await?;
    let pty = spawn_tui(&world, (120, 36))?;
    wait_screen(&pty, COMPOSER, 15).await?;
    wait_screen(&pty, "branch answer", 15).await?;
    wait_screen_clear(&pty, &["Opening the session"], 15).await?;

    pty.write_str("draft")?;
    wait_screen(&pty, "▸ draft", 5).await?;
    assert_two_escapes_offer_no_tree(&pty).await?;
    pty.write(&[0x7f; 5])?;
    wait_screen(&pty, COMPOSER, 5).await?;

    pty.write(ESC)?;
    wait_screen(&pty, ESCAPE_AGAIN, 3).await?;
    pty.write_str("x")?;
    wait_screen_clear(&pty, &[ESCAPE_AGAIN], 1).await?;
    pty.write(&[0x7f])?;
    wait_screen(&pty, COMPOSER, 5).await?;
    let offered_at = Instant::now();
    pty.write(ESC)?;
    wait_screen(&pty, ESCAPE_AGAIN, 3).await?;
    assert_screen_absent(&pty, TREE);
    wait_screen_clear(&pty, &[ESCAPE_AGAIN], 10).await?;
    let offered_for = offered_at.elapsed();
    assert!(offered_for >= SHORTEST_OFFER, "{offered_for:?}");
    pty.write(ESC)?;
    pty.write(ESC)?;
    wait_screen(&pty, TREE, 3).await?;
    wait_screen(&pty, "third answer", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE, ESCAPE_AGAIN], 5).await?;
    type_into_composer(&pty, "y").await?;
    assert_screen_absent(&pty, TREE);
    leave(pty).await
}

#[tokio::test]
async fn escape_opens_no_tree_before_the_first_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    echo_harness(&world);
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        world.root.path(),
        120,
        36,
    )?;
    wait_screen(&pty, COMPOSER, 15).await?;
    assert_two_escapes_offer_no_tree(&pty).await?;
    leave(pty).await
}
