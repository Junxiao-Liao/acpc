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

async fn screen_of_a_resumed_session(
    ready: &str,
    assignments: impl FnOnce(&str) -> Vec<Value>,
) -> anyhow::Result<String> {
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
    wait_screen(&pty, ready, 10).await?;
    settle(300).await;
    let screen = pty.screen_text();
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(screen)
}

fn rows_of(screen: &str, text: &str) -> usize {
    screen
        .lines()
        .filter_map(|line| line.split(['┃', '│']).next())
        .filter(|row| row.trim() == text)
        .count()
}

#[tokio::test]
async fn the_same_report_from_a_second_assignment_is_shown_again() -> anyhow::Result<()> {
    let screen = screen_of_a_resumed_session("second task", |session| {
        [
            assignment(session, "worker-one", 1, "first task", &[], "REPORT-DONE"),
            assignment(session, "worker-two", 2, "second task", &[], "REPORT-DONE"),
        ]
        .concat()
    })
    .await?;
    assert_eq!(
        rows_of(&screen, "REPORT-DONE"),
        2,
        "a worker report is missing:\n{screen}"
    );
    Ok(())
}

#[tokio::test]
async fn a_report_of_messages_already_on_the_screen_is_not_repeated() -> anyhow::Result<()> {
    let screen = screen_of_a_resumed_session("The parser works.", |session| {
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
    assert_eq!(rows_of(&screen, "I read the files."), 1, "{screen}");
    assert_eq!(rows_of(&screen, "The parser works."), 1, "{screen}");
    Ok(())
}

#[tokio::test]
async fn a_long_report_keeps_its_end() -> anyhow::Result<()> {
    let report = format!("{}THE-RESULT", "One more finding. ".repeat(500));
    let screen = screen_of_a_resumed_session("THE-RESULT", |session| {
        assignment(session, "worker-one", 1, "find everything", &[], &report)
    })
    .await?;
    assert!(!screen.contains("[the rest is not shown]"), "{screen}");
    Ok(())
}

#[tokio::test]
async fn a_shortened_report_of_a_message_already_on_the_screen_is_not_repeated()
-> anyhow::Result<()> {
    let screen = screen_of_a_resumed_session("THE-RESULT", |session| {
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
    assert_eq!(rows_of(&screen, message), 1, "{screen}");
    assert!(!screen.contains("[earlier text omitted]"), "{screen}");
    Ok(())
}
