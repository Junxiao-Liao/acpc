use serde_json::json;

use super::support::*;

const WORKER_EVENTS: usize = 30_000;

#[tokio::test]
async fn filters_search_and_folds_change_the_shown_rows() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    echo_harness(&world);
    branching_conversation(&world).await?;
    let pty = spawn_tui(&world, (120, 36))?;
    wait_screen(&pty, "branch answer", 15).await?;
    open_tree(&pty, "third answer").await?;
    assert_screen_absent(&pty, "weighing options");
    pty.write(TAB)?;
    settle(150).await;
    assert_screen(&pty, "Read parser.rs");
    pty.write(HOME)?;
    wait_screen(&pty, "↑ filter", 5).await?;
    pty.write(UP)?;
    wait_screen(&pty, "←→ filter · ↓ tree · Esc back", 5).await?;
    pty.write(RIGHT)?;
    wait_screen_clear(&pty, &["Read parser.rs"], 5).await?;
    assert_screen(&pty, "first answer");
    pty.write(RIGHT)?;
    wait_screen_clear(&pty, &["agent  first answer"], 5).await?;
    assert_eq!(list_rows(&pty).len(), 3, "{:#?}", list_rows(&pty));
    pty.write(RIGHT)?;
    wait_screen(&pty, "think  weighing options", 5).await?;
    assert_screen(&pty, "choice Allowed once · Run the tests");
    pty.write(DOWN)?;
    wait_screen(&pty, "←→ fold", 5).await?;
    select_row(&pty, "weighing options").await?;
    wait_screen(&pty, "The turn goes on after this step", 5).await?;
    assert_screen_absent(&pty, "Enter ");
    pty.write(HOME)?;
    pty.write(UP)?;
    wait_screen(&pty, "←→ filter · ↓ tree · Esc back", 5).await?;
    pty.write(LEFT)?;
    wait_screen_clear(&pty, &["weighing options"], 5).await?;
    click_text(&pty, "default")?;
    wait_screen(&pty, "Read parser.rs", 5).await?;

    pty.write_str("iside")?;
    wait_screen(&pty, "Nothing matches", 5).await?;
    wait_screen(&pty, "←→ cursor", 5).await?;
    pty.write(HOME)?;
    pty.write(RIGHT)?;
    pty.write_str("n")?;
    wait_screen(&pty, "inside", 5).await?;
    wait_screen(&pty, "Read parser.rs", 5).await?;
    let rows = list_rows(&pty);
    assert_eq!(rows.len(), 1, "{rows:#?}");
    assert!(rows[0].contains("Read parser.rs"), "{rows:#?}");
    pty.write(END)?;
    pty.write_str(" and more")?;
    wait_screen(&pty, "Nothing matches", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Esc close", 5).await?;
    assert_eq!(list_rows(&pty).len(), 9, "{:#?}", list_rows(&pty));

    pty.write_str("/slash")?;
    wait_screen(&pty, "/slash", 5).await?;
    wait_screen(&pty, "Nothing matches", 5).await?;
    pty.write(LEFT)?;
    pty.write(LEFT)?;
    pty.write_str("x")?;
    wait_screen(&pty, "/slaxsh", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Esc close", 5).await?;
    assert_eq!(list_rows(&pty).len(), 9, "{:#?}", list_rows(&pty));

    select_row(&pty, "Read parser.rs").await?;
    pty.write(LEFT)?;
    wait_screen_clear(&pty, &["other direction", "second answer"], 5).await?;
    assert_screen(&pty, "▸ ▌ tool   ✓ Read parser.rs");
    pty.write(LEFT)?;
    settle(150).await;
    pty.write(RIGHT)?;
    settle(150).await;
    pty.write(RIGHT)?;
    wait_screen(&pty, "other direction", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE], 5).await?;
    leave(pty).await
}

#[tokio::test]
async fn the_tree_fits_a_narrow_window() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    echo_harness(&world);
    branching_conversation(&world).await?;
    let pty = spawn_tui(&world, (60, 20))?;
    wait_screen(&pty, "branch answer", 15).await?;
    open_tree(&pty, "third answer").await?;
    let screen = pty.screen_text();
    let lines: Vec<_> = screen.lines().map(str::trim_end).collect();
    assert!(
        lines[0].contains("default  messages  user  all") && !lines[0].contains("Tab"),
        "{screen}"
    );
    assert!(list_rows(&pty)[4].contains("here · "), "{screen}");
    let preview = lines.iter().rposition(|line| *line == "  branch answer");
    assert!(preview.is_some_and(|row| row > 11), "{screen}");
    select_row(&pty, "second question").await?;
    wait_screen(&pty, "Enter edit and send again · Esc close", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE], 5).await?;
    leave(pty).await
}

#[tokio::test]
async fn a_long_session_opens_its_tree_without_reading_worker_output() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    echo_harness(&world);
    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    let cwd = dunce::canonicalize(&world.workspace)?.display().to_string();
    let lead = Uuid::new_v4();
    store.create(lead, &cwd).await?;
    let bound = event(
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "old", "cwd": cwd}),
    );
    let of_worker = |index: usize| {
        event(
            json!({"kind": "orchestration_update", "session_id": "scout", "update": {
                "sessionUpdate": "agent_message_chunk", "messageId": "scouted",
                "content": {"type": "text", "text": format!("private words {index} ")},
            }}),
        )
    };
    let report = event(
        json!({"kind": "orchestration_update", "session_id": lead, "update": {
            "sessionUpdate": "session_message", "senderSessionId": "scout",
            "recipientSessionId": lead, "parent_session_id": lead, "worker_name": "scout",
            "terminalStopReason": "completed",
            "content": [{"type": "text", "text": "the scout is back"}],
        }}),
    );
    let steps = (0..WORKER_EVENTS)
        .map(of_worker)
        .chain([report, answer("answer-1", "final answer")])
        .collect();
    let events = [bound].into_iter().chain(turn("send a scout", steps));
    store.append_batch(lead, events.collect()).await?;
    drop(store);
    let pty = spawn_tui(&world, (120, 36))?;
    wait_screen(&pty, "final answer", 20).await?;
    open_tree(&pty, "worker ✓ scout: the scout is back").await?;
    let rows = list_rows(&pty);
    assert_eq!(rows.len(), 3, "{rows:#?}");
    assert_screen_absent(&pty, "private words");
    pty.write(ESC)?;
    wait_screen_clear(&pty, &[TREE], 5).await?;
    leave(pty).await
}
