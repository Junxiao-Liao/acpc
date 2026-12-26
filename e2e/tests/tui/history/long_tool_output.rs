use super::support::*;

fn command_that_printed(call: &str, pieces: &[&str]) -> Vec<Value> {
    let started = json!({
        "sessionUpdate": "tool_call",
        "toolCallId": call,
        "title": call,
        "status": "in_progress",
    });
    let printed = pieces.iter().map(|piece| {
        json!({
            "sessionUpdate": "tool_call_content_chunk",
            "toolCallId": call,
            "content": {"type": "content", "content": {"type": "text", "text": piece}},
        })
    });
    let ended = json!({
        "sessionUpdate": "tool_call_update",
        "toolCallId": call,
        "status": "completed",
    });
    std::iter::once(started)
        .chain(printed)
        .chain([ended])
        .map(|update| agent_update(&update))
        .collect()
}

#[tokio::test]
async fn the_end_of_a_long_output_is_shown() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let turn_id = Uuid::new_v4().to_string();
    let build_log = format!("{}build failed at the end\n", "compiling\n".repeat(20_000));
    let endless_line = "x".repeat(3 * 1024 * 1024);
    let first = format!("first line\n{endless_line}");
    let middle = format!("{endless_line}\nmiddle\n{endless_line}");
    let last = format!("{endless_line}\nlast line\n");
    let pieces = [first.as_str(), &endless_line, &middle, &endless_line, &last];
    let mut events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "build it", "turn_id": turn_id}),
    ];
    events.extend(command_that_printed("build", &[&build_log]));
    events.extend(command_that_printed("endless", &pieces));
    events.push(json!({"kind": "prompt_finished", "turn_id": turn_id}));
    insert_seed(
        &world.data_dir,
        &Uuid::new_v4().to_string(),
        &cwd,
        now_ms(),
        events,
    )
    .await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "last line", 30).await?;
    let screen = pty.screen_text();
    for shown in [
        "+19996 more lines",
        "build failed at the end",
        "first line",
        "[3 lines not shown]",
    ] {
        assert!(screen.contains(shown), "{shown} is missing:\n{screen}");
    }
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
