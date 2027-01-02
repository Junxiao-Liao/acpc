use super::support::*;

async fn corrupt_checkpoint(data_dir: &Path) -> anyhow::Result<String> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT head, state_json, facts_json, checksum FROM session_history_checkpoints LIMIT 1",
            (),
        )
        .await?;
    let original_checksum = {
        let row = rows
            .next()
            .ok_or_else(|| anyhow::anyhow!("opening latest history did not create a checkpoint"))?;
        row.get::<String>(3)?
    };
    drop(rows);
    connection
        .execute(
            "UPDATE session_history_checkpoints SET checksum = 'corrupted'",
            (),
        )
        .await?;
    Ok(original_checksum)
}

async fn assert_checkpoint_rebuilt(data_dir: &Path, original_checksum: &str) -> anyhow::Result<()> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT checksum FROM session_history_checkpoints LIMIT 1",
            (),
        )
        .await?;
    let repaired = rows
        .next()
        .ok_or_else(|| anyhow::anyhow!("checkpoint row missing after rebuild"))?
        .get::<String>(0)?;
    assert_ne!(repaired, "corrupted", "mutated checkpoint was not rebuilt");
    assert_eq!(
        repaired, original_checksum,
        "rebuilt checkpoint changed unexpectedly"
    );
    Ok(())
}

#[tokio::test]
async fn large_history_paging_and_checkpoint() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &cwd, 13, true, false).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12").await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "large history open exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "latest marker missing from 10000-row history"
    );
    assert!(
        !out.contains("answer-0"),
        "oldest turn unexpectedly included in latest page"
    );

    let original_checksum = corrupt_checkpoint(&world.data_dir).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12").await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mutated checkpoint open exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "mutated checkpoint prevented correct rebuild"
    );
    assert_checkpoint_rebuilt(&world.data_dir, &original_checksum).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer-12", 15).await?;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("answer-0"),
        "older turn visible before paging"
    );
    turn_pages_until_shown(&pty, PAGE_UP, "answer-0").await?;
    let final_screen = pty.screen_text();
    assert!(
        final_screen.contains("answer-0"),
        "older page did not load:\n{final_screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "older history paging exited with {:?}",
        outcome.status
    );
    assert!(
        final_screen.contains("answer-0"),
        "older page did not load: {final_screen}"
    );
    Ok(())
}

fn long_conversation(cwd: &str, turns: i64) -> Vec<Value> {
    let opening = [
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
    ];
    let of_turn = |turn: i64| {
        let turn_id = Uuid::new_v4().to_string();
        let said = |update: &str, text: String| {
            agent_update(
                &json!({"sessionUpdate": update, "content": {"type": "text", "text": text}}),
            )
        };
        [
            json!({"kind": "prompt_submitted", "text": format!("question-{turn}."), "turn_id": turn_id}),
            said("agent_thought_chunk", format!("thought-{turn}.")),
            said("agent_message", format!("answer-{turn}.")),
            json!({"kind": "prompt_finished", "turn_id": turn_id}),
        ]
    };
    opening
        .into_iter()
        .chain((0..turns).flat_map(of_turn))
        .collect()
}

#[tokio::test]
async fn a_conversation_read_from_its_beginning_has_no_gap() -> anyhow::Result<()> {
    const TURNS: i64 = 70;
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let id = Uuid::new_v4().to_string();
    let events = long_conversation(&cwd, TURNS);
    insert_seed(&world.data_dir, &id, &cwd, now_ms(), events).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer-69.", 15).await?;
    let screen = pty.screen_text();
    let last_thought = screen
        .lines()
        .enumerate()
        .filter(|(_, line)| line.contains("Thought (1 line)"))
        .last()
        .ok_or_else(|| anyhow::anyhow!("no folded thought:\n{screen}"))?;
    pty.write(&mouse_click(8, last_thought.0 as u16 + 1))?;
    wait_screen(&pty, "thought-69.", 5).await?;

    turn_pages_until_shown(&pty, PAGE_UP, "question-0.").await?;
    let mut missing: Vec<i64> = (0..TURNS).collect();
    let mut screen = pty.screen_text();
    missing.retain(|turn| !screen.contains(&format!("answer-{turn}.")));
    while !screen.contains("thought-69.") {
        let before = screen;
        screen =
            press_and_wait_until(&pty, PAGE_DOWN, "the next page", |now| now != before).await?;
        missing.retain(|turn| !screen.contains(&format!("answer-{turn}.")));
    }
    pty.write(END)?;
    screen = wait_until_screen(&pty, "the last answer", |now| now.contains("answer-69.")).await?;
    missing.retain(|turn| !screen.contains(&format!("answer-{turn}.")));
    assert!(missing.is_empty(), "turns {missing:?} are gone");
    wait_screen(&pty, "thought-69.", 5).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
