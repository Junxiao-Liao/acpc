use super::support::*;

async fn opened(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    echo_harness(world);
    branching_conversation(world).await?;
    let pty = spawn_tui(world, (120, 36))?;
    wait_screen(&pty, "branch answer", 15).await?;
    open_tree(&pty, "third answer").await?;
    Ok(pty)
}

#[tokio::test]
async fn a_message_can_be_changed_and_sent_again() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = opened(&world).await?;
    select_row(&pty, "second question").await?;
    wait_screen(&pty, "Enter edit and send again", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, CONTINUES, 5).await?;
    wait_screen(&pty, "▸ second question", 5).await?;
    wait_screen(&pty, "second answer", 5).await?;
    assert_screen_absent(&pty, "third answer");
    assert!(sent_texts(&world).is_empty(), "{:?}", sent_texts(&world));
    type_line(&pty, " with more detail").await?;
    let texts = wait_for_sent_texts(&world, 1).await?;
    let (earlier, message) = split_earlier_conversation(&texts[0]);
    assert_eq!(message, "second question with more detail");
    assert!(earlier.contains("second answer"), "{earlier}");
    assert!(!earlier.contains("second question"), "{earlier}");
    assert!(!earlier.contains("third answer"), "{earlier}");
    wait_screen(&pty, "echoed", 8).await?;
    assert_eq!(sent_texts(&world), texts);
    leave(pty).await
}

#[tokio::test]
async fn the_first_message_can_be_changed_and_starts_without_context() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = opened(&world).await?;
    select_row(&pty, "first question").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, CONTINUES, 5).await?;
    wait_screen(&pty, "▸ first question", 5).await?;
    assert_screen_absent(&pty, "first answer");
    type_line(&pty, " again").await?;
    let texts = wait_for_sent_texts(&world, 1).await?;
    assert_eq!(texts, ["first question again"]);
    wait_screen(&pty, "echoed", 8).await?;
    open_tree(&pty, "third answer").await?;
    let rows = list_rows(&pty);
    assert!(
        rows[0].contains("├─ ▾ ▌ user   first question again"),
        "{rows:#?}"
    );
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE], 5).await?;
    leave(pty).await
}

#[tokio::test]
async fn a_conversation_goes_on_right_after_a_step_inside_a_turn() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pty = opened(&world).await?;
    select_row(&pty, "first answer").await?;
    wait_screen(&pty, "Enter continue from here", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, CONTINUES, 5).await?;
    wait_screen(&pty, "first answer", 5).await?;
    assert_screen_absent(&pty, "Read parser.rs");
    type_line(&pty, "a third way").await?;
    let texts = wait_for_sent_texts(&world, 1).await?;
    let (earlier, message) = split_earlier_conversation(&texts[0]);
    assert_eq!(message, "a third way");
    assert!(earlier.contains("first answer"), "{earlier}");
    assert!(!earlier.contains("second answer"), "{earlier}");
    wait_screen(&pty, "echoed", 8).await?;
    open_tree(&pty, "branch answer").await?;
    let rows = list_rows(&pty);
    let asked = rows.iter().filter(|row| row.contains("first question"));
    assert_eq!(asked.count(), 1, "{rows:#?}");
    assert!(rows[2].contains("├─ ▾ ▌ user   a third way"), "{rows:#?}");
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE], 5).await?;
    leave(pty).await
}
