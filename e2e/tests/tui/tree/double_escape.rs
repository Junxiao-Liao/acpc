use super::support::*;

const ESCAPE_AGAIN: &str = "Esc again opens the tree";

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
    for _ in 0..2 {
        pty.write(ESC)?;
        settle(200).await;
    }
    assert_screen_absent(&pty, TREE);
    assert_screen_absent(&pty, ESCAPE_AGAIN);
    pty.write(&[0x7f; 5])?;
    settle(200).await;

    pty.write(ESC)?;
    wait_screen(&pty, ESCAPE_AGAIN, 3).await?;
    pty.write_str("x")?;
    wait_screen_clear(&pty, &[ESCAPE_AGAIN], 1).await?;
    pty.write(&[0x7f])?;
    settle(200).await;
    pty.write(ESC)?;
    settle(300).await;
    assert_screen_absent(&pty, TREE);
    settle(2500).await;
    assert_screen(&pty, ESCAPE_AGAIN);
    pty.write(ESC)?;
    wait_screen(&pty, TREE, 3).await?;
    wait_screen(&pty, "third answer", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE, ESCAPE_AGAIN], 5).await?;
    settle(300).await;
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
    for _ in 0..2 {
        pty.write(ESC)?;
        settle(200).await;
    }
    assert_screen_absent(&pty, TREE);
    assert_screen_absent(&pty, ESCAPE_AGAIN);
    leave(pty).await
}
