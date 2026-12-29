use super::support::*;

fn tier_session(id: &str, cwd: &str) -> Vec<Value> {
    let first = Uuid::new_v4().to_string();
    let second = Uuid::new_v4().to_string();
    let scoped = |session: &str, update: Value| json!({"kind": "orchestration_update", "session_id": session, "update": update});
    let worker = json!({"title": "helper", "tier": "worker", "spawn_seq": 1});
    let of_worker = |mut update: Value| {
        if let (Some(fields), Some(details)) = (update.as_object_mut(), worker.as_object()) {
            fields.extend(details.clone());
        }
        scoped(id, update)
    };
    vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "ask the helper", "turn_id": first}),
        of_worker(
            json!({"sessionUpdate": "subagent_update", "sessionId": "worker-one", "state": {"state": "running"}}),
        ),
        of_worker(json!({
            "sessionUpdate": "session_message",
            "senderSessionId": id,
            "recipientSessionId": "worker-one",
            "content": [{"type": "text", "text": "count the files"}],
        })),
        of_worker(json!({
            "sessionUpdate": "session_message",
            "senderSessionId": "worker-one",
            "recipientSessionId": id,
            "content": [{"type": "text", "text": "REPORT OF THE HELPER"}],
        })),
        scoped(
            id,
            json!({"sessionUpdate": "agent_message_chunk", "messageId": "m1", "content": {"type": "text", "text": "ANSWER OF"}}),
        ),
        scoped(
            id,
            json!({"sessionUpdate": "agent_message", "messageId": "m1", "content": [{"type": "text", "text": "ANSWER OF THE LEAD"}]}),
        ),
        json!({"kind": "prompt_finished", "turn_id": first}),
        json!({"kind": "prompt_submitted", "text": "and again", "turn_id": second}),
        json!({"kind": "prompt_failed", "turn_id": second, "reason": "rate limit reached"}),
    ]
}

async fn close(pty: PtySessionHandle) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn a_session_with_workers_is_exported_and_copied_whole() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let id = Uuid::new_v4().to_string();
    insert_seed(
        &world.data_dir,
        &id,
        &cwd,
        now_ms(),
        tier_session(&id, &cwd),
    )
    .await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "rate limit reached", 10).await?;
    assert_screen(&pty, "ANSWER OF THE LEAD");
    assert_screen(&pty, "Worker · helper");
    let shown = pty.screen_text();
    let in_conversation = |line: &str| {
        line.split('│')
            .next()
            .is_some_and(|row| row.trim() == "▸ helper: REPORT OF THE HELPER")
    };
    assert!(shown.lines().any(in_conversation), "{shown}");

    pty.write_str("/export talk.md\r")?;
    wait_screen(&pty, "Exported to talk.md", 5).await?;
    let exported = std::fs::read_to_string(world.workspace.join("talk.md"))?;
    pty.write_str("/copy all\r")?;
    wait_screen(&pty, "Copied conversation · 2 turns", 5).await?;
    let copied = pty.wait_for_clipboard(0).await?;
    for text in [
        "ask the helper",
        "count the files",
        "### helper",
        "REPORT OF THE HELPER",
        "ANSWER OF",
        "ANSWER OF THE LEAD",
        "and again",
        "rate limit reached",
    ] {
        assert_eq!(exported.matches(text).count(), copied.matches(text).count());
        assert!(exported.contains(text), "{text}: {exported}");
    }
    assert_eq!(exported.matches("ANSWER OF").count(), 1, "{exported}");
    let worker =
        "### helper\n\n> count the files\n\nREPORT OF THE HELPER\n\n### main\n\nANSWER OF THE LEAD";
    assert_eq!(exported.matches(worker).count(), 1, "{exported}");
    close(pty).await
}

#[tokio::test]
async fn copying_everything_starts_at_the_first_turn() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let workspace = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &workspace, 30, false, false).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer-29", 10).await?;
    pty.write_str("/copy all\r")?;
    wait_screen(&pty, "Copied conversation · 30 turns", 5).await?;
    let copied = pty.wait_for_clipboard(0).await?;
    for turn in 0..30 {
        let exchange = format!("## User\n\nquestion-{turn}\n\n### main\n\nanswer-{turn}");
        assert!(copied.contains(&exchange), "{copied}");
    }
    close(pty).await
}

#[tokio::test]
async fn an_export_goes_where_it_is_sent_and_replaces_only_itself() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let workspace = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &workspace, 2, false, false).await?;
    let notes = world.workspace.join("notes.md");
    std::fs::write(&notes, "my own notes")?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer-1", 10).await?;
    for _ in 0..2 {
        pty.write_str("/export notes.md\r")?;
        wait_screen(&pty, "Exported to notes-2.md", 5).await?;
        pty.write_str("/copy\r")?;
        wait_screen_clear(&pty, &["Exported to"], 5).await?;
    }
    assert_eq!(std::fs::read_to_string(&notes)?, "my own notes");
    assert!(std::fs::read_to_string(world.workspace.join("notes-2.md"))?.contains("answer-1"));
    assert_eq!(std::fs::read_dir(&world.workspace)?.count(), 2);

    pty.write_str("/export ../elsewhere.md\r")?;
    wait_screen(&pty, "elsewhere.md", 5).await?;
    wait_screen(&pty, "Exported to", 5).await?;
    assert!(std::fs::read_to_string(world.path("elsewhere.md"))?.contains("answer-1"));

    pty.write_str("/export missing/talk.md\r")?;
    wait_screen(&pty, "Not exported: there is no folder", 5).await?;
    close(pty).await
}
