use super::support::*;

fn chunk(message_id: &str, content: &str) -> Value {
    agent_update(&json!({
        "sessionUpdate": "agent_message_chunk",
        "messageId": message_id,
        "content": {"type": "text", "text": content},
    }))
}

fn tool_call(id: &str, title: &str) -> Value {
    agent_update(&json!({
        "sessionUpdate": "tool_call",
        "toolCallId": id,
        "title": title,
        "status": "completed",
    }))
}

fn message(message_id: &str, content: &str) -> Value {
    agent_update(&json!({
        "sessionUpdate": "agent_message",
        "messageId": message_id,
        "content": [{"type": "text", "text": content}],
    }))
}

#[tokio::test]
async fn messages_stay_editable_after_an_earlier_tool_row_is_removed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let turn_id = Uuid::new_v4().to_string();
    let events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "look it up", "turn_id": turn_id}),
        tool_call("temporary", "temporary lookup"),
        chunk("answer", "draft answer"),
        tool_call("kept", "kept lookup"),
        agent_update(&json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "temporary",
            "status": "deleted",
        })),
        message("answer", "final answer"),
        json!({"kind": "prompt_finished", "turn_id": turn_id}),
    ];
    insert_seed(
        &world.data_dir,
        &Uuid::new_v4().to_string(),
        &cwd,
        now_ms(),
        events,
    )
    .await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "final answer", 10).await?;
    assert_screen_absent(&pty, "temporary lookup");
    assert_screen_absent(&pty, "draft answer");
    let screen = pty.screen_text();
    let row_of = |needle: &str| screen.lines().position(|line| line.contains(needle));
    assert!(
        row_of("final answer") < row_of("kept lookup"),
        "the corrected message moved behind a later row:\n{screen}"
    );
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
