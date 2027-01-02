use super::support::*;

fn worker_update(session: &str, update: &Value) -> Value {
    json!({"kind": "orchestration_update", "session_id": session, "update": update})
}

fn assignment(
    session: &str,
    worker: &str,
    spawn_seq: u64,
    task: &str,
    messages: &[&str],
    report: &str,
) -> Vec<Value> {
    let details = json!({"title": "helper", "tier": "worker", "spawn_seq": spawn_seq});
    let started = [
        json!({"sessionUpdate": "subagent_update", "sessionId": worker, "state": {"state": "running"}}),
        json!({
            "sessionUpdate": "session_message",
            "senderSessionId": session,
            "recipientSessionId": worker,
            "content": [{"type": "text", "text": task}],
        }),
    ];
    let streamed = messages.iter().enumerate().map(|(index, text)| {
        let chunk = json!({
            "sessionUpdate": "agent_message_chunk",
            "messageId": format!("message-{index}"),
            "content": {"type": "text", "text": text},
        });
        worker_update(worker, &chunk)
    });
    let ended = [
        json!({
            "sessionUpdate": "session_message",
            "senderSessionId": worker,
            "recipientSessionId": session,
            "content": [{"type": "text", "text": report}],
        }),
        json!({
            "sessionUpdate": "subagent_update",
            "sessionId": worker,
            "state": {"state": "idle", "stopReason": "completed"},
        }),
    ];
    let from_lead = |mut update: Value| {
        if let (Some(fields), Some(details)) = (update.as_object_mut(), details.as_object()) {
            fields.extend(details.clone());
        }
        worker_update(session, &update)
    };
    started
        .into_iter()
        .map(from_lead)
        .chain(streamed)
        .chain(ended.into_iter().map(from_lead))
        .collect()
}

struct ShownSession {
    conversation: String,
    worker: String,
}

async fn resumed_session(
    result: &str,
    assignments: impl FnOnce(&str) -> Vec<Value>,
) -> anyhow::Result<ShownSession> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let session = Uuid::new_v4().to_string();
    let turn_id = Uuid::new_v4().to_string();
    let mut events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "ask the helper", "turn_id": turn_id}),
    ];
    events.extend(assignments(&session));
    events.push(json!({"kind": "prompt_finished", "turn_id": turn_id}));
    insert_seed(&world.data_dir, &session, &cwd, now_ms(), events).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "Worker · helper · done", 10).await?;
    wait_screen_clear(&pty, &["Opening the session"], 10).await?;
    let conversation = pty.screen_text();
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "acpc › Worker · helper", 5).await?;
    pty.write(END)?;
    wait_screen(&pty, result, 5).await?;
    let worker = pty.screen_text();
    pty.write(ESC)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(ShownSession {
        conversation,
        worker,
    })
}

fn rows_of(screen: &str, text: &str) -> usize {
    screen
        .lines()
        .filter_map(|line| line.split(['┃', '│']).next())
        .filter(|row| row.trim() == text)
        .count()
}

#[tokio::test]
async fn reports_are_folded_in_the_conversation() -> anyhow::Result<()> {
    let shown = resumed_session("REPORT-DONE", |session| {
        [
            assignment(session, "worker-one", 1, "first task", &[], "REPORT-DONE"),
            assignment(session, "worker-two", 2, "second task", &[], "REPORT-DONE"),
        ]
        .concat()
    })
    .await?;
    let conversation = shown.conversation;
    assert_eq!(
        conversation.matches("✓ Worker · helper · done").count(),
        2,
        "{conversation}"
    );
    assert_eq!(
        rows_of(&conversation, "▸ helper: REPORT-DONE"),
        2,
        "{conversation}"
    );
    for hidden in ["first task", "second task"] {
        assert!(!conversation.contains(hidden), "{hidden}: {conversation}");
    }
    assert_eq!(rows_of(&shown.worker, "REPORT-DONE"), 1, "{}", shown.worker);
    Ok(())
}

#[tokio::test]
async fn a_report_of_messages_already_shown_is_not_repeated() -> anyhow::Result<()> {
    let shown = resumed_session("The parser works.", |session| {
        assignment(
            session,
            "worker-one",
            1,
            "check the parser",
            &["I read the files.", "The parser works."],
            "I read the files.\nThe parser works.",
        )
    })
    .await?;
    let folded = "▸ helper: I read the files. (2 lines)";
    assert_eq!(
        rows_of(&shown.conversation, folded),
        1,
        "{}",
        shown.conversation
    );
    assert!(
        !shown.conversation.contains("The parser works."),
        "{}",
        shown.conversation
    );
    for message in ["I read the files.", "The parser works."] {
        assert_eq!(rows_of(&shown.worker, message), 1, "{}", shown.worker);
    }
    Ok(())
}

#[tokio::test]
async fn a_long_report_keeps_its_end() -> anyhow::Result<()> {
    let report = format!("{}THE-RESULT", "One more finding. ".repeat(500));
    let shown = resumed_session("THE-RESULT", |session| {
        assignment(session, "worker-one", 1, "find everything", &[], &report)
    })
    .await?;
    assert!(
        !shown.worker.contains("[the rest is not shown]"),
        "{}",
        shown.worker
    );
    Ok(())
}

#[tokio::test]
async fn a_shortened_report_is_shown_whole_and_once() -> anyhow::Result<()> {
    let shown = resumed_session("THE-RESULT", |session| {
        assignment(
            session,
            "worker-one",
            1,
            "find everything",
            &["First finding. Second finding. THE-RESULT"],
            "[earlier text omitted]\nond finding. THE-RESULT",
        )
    })
    .await?;
    let message = "First finding. Second finding. THE-RESULT";
    assert_eq!(rows_of(&shown.worker, message), 1, "{}", shown.worker);
    assert_eq!(shown.worker.matches("THE-RESULT").count(), 1);
    Ok(())
}
