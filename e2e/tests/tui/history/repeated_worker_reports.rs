use super::support::*;

fn worker_update(session: &str, update: &Value) -> Value {
    json!({"kind": "orchestration_update", "session_id": session, "update": update})
}

fn assignment(session: &str, worker: &str, spawn_seq: u64, task: &str) -> Vec<Value> {
    let details = json!({"title": "helper", "tier": "worker", "spawn_seq": spawn_seq});
    let updates = [
        json!({"sessionUpdate": "subagent_update", "sessionId": worker, "state": {"state": "running"}}),
        json!({
            "sessionUpdate": "session_message",
            "senderSessionId": session,
            "recipientSessionId": worker,
            "content": [{"type": "text", "text": task}],
        }),
        json!({
            "sessionUpdate": "session_message",
            "senderSessionId": worker,
            "recipientSessionId": session,
            "content": [{"type": "text", "text": "REPORT-DONE"}],
        }),
        json!({
            "sessionUpdate": "subagent_update",
            "sessionId": worker,
            "state": {"state": "idle", "stopReason": "completed"},
        }),
    ];
    updates
        .into_iter()
        .map(|mut update| {
            if let (Some(fields), Some(details)) = (update.as_object_mut(), details.as_object()) {
                fields.extend(details.clone());
            }
            worker_update(session, &update)
        })
        .collect()
}

#[tokio::test]
async fn the_same_report_from_a_second_assignment_is_shown_again() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let session = Uuid::new_v4().to_string();
    let turn_id = Uuid::new_v4().to_string();
    let mut events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "ask the helper twice", "turn_id": turn_id}),
    ];
    events.extend(assignment(&session, "worker-one", 1, "first task"));
    events.extend(assignment(&session, "worker-two", 2, "second task"));
    events.push(json!({"kind": "prompt_finished", "turn_id": turn_id}));
    insert_seed(&world.data_dir, &session, &cwd, now_ms(), events).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "second task", 10).await?;
    settle(300).await;
    let screen = pty.screen_text();
    let reports = screen
        .lines()
        .filter_map(|line| line.split(['┃', '│']).next())
        .filter(|row| row.trim() == "REPORT-DONE")
        .count();
    assert_eq!(reports, 2, "a worker report is missing:\n{screen}");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
