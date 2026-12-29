use super::support::*;

#[tokio::test]
async fn both_ways_of_a_branched_conversation_are_shown_and_can_be_opened() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    echo_harness(&world);
    branching_conversation(&world).await?;
    let pty = spawn_tui(&world, (120, 36))?;
    wait_screen(&pty, "branch answer", 15).await?;
    open_tree(&pty, "third answer").await?;
    let rows = list_rows(&pty);
    let places: Vec<_> = [
        "user   first question",
        "agent  first answer",
        "tool   ✓ Read parser.rs",
        "├─ ▾ ▌ user   other direction",
        "agent  branch answer",
        "└─ ▾   agent  second answer",
        "user   second question",
        "agent  third answer",
        "tool   ◌ Edit lexer.rs",
    ]
    .into_iter()
    .map(|wanted| rows.iter().position(|row| row.contains(wanted)))
    .collect();
    assert_eq!(places, (0..9).map(Some).collect::<Vec<_>>(), "{rows:#?}");
    assert_eq!(rows.len(), 9, "{rows:#?}");
    assert!(rows[4].contains("here · "), "{rows:#?}");
    assert!(rows[4].starts_with("▸ "), "{rows:#?}");
    assert_screen(&pty, "Enter close");

    pty.write(END)?;
    wait_screen(&pty, "Enter open branch", 5).await?;
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &[TREE, "branch answer"], 8).await?;
    wait_screen(&pty, "third answer", 8).await?;
    open_tree(&pty, "branch answer").await?;
    let rows = list_rows(&pty);
    assert!(rows[6].contains("tool   ◌ Edit lexer.rs"), "{rows:#?}");
    assert!(rows[6].contains("here · "), "{rows:#?}");
    pty.write(ENTER)?;
    wait_screen_clear(&pty, &[TREE], 5).await?;
    assert!(sent_texts(&world).is_empty());
    leave(pty).await
}

#[tokio::test]
async fn a_branch_keeps_its_whole_way_when_the_first_session_is_deleted() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    echo_harness(&world);
    let sessions = branching_conversation(&world).await?;
    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    store.delete_session(sessions.root).await?;
    drop(store);
    let pty = spawn_tui(&world, (120, 36))?;
    wait_screen(&pty, "branch answer", 15).await?;
    open_tree(&pty, "here · ").await?;
    let rows = list_rows(&pty);
    assert_eq!(rows.len(), 5, "{rows:#?}");
    assert!(rows[0].contains("user   first question"), "{rows:#?}");
    assert!(rows[4].contains("agent  branch answer"), "{rows:#?}");
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE], 5).await?;
    leave(pty).await
}
