use super::support::*;

#[tokio::test]
async fn a_resumed_session_still_shows_why_turns_failed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let failed_turn = Uuid::new_v4().to_string();
    let interrupted_turn = Uuid::new_v4().to_string();
    let events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "first question", "turn_id": failed_turn}),
        agent_update(&json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "partial answer"},
        })),
        json!({"kind": "prompt_failed", "turn_id": failed_turn, "reason": "provider is overloaded"}),
        json!({"kind": "handoff_compiled", "from_harness": "main", "to_harness": "main", "summarized": false}),
        json!({"kind": "prompt_submitted", "text": "second question", "turn_id": interrupted_turn}),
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
    wait_screen(&pty, "second question", 10).await?;
    wait_screen(&pty, "Turn failed: provider is overloaded", 5).await?;
    wait_screen(&pty, "Turn interrupted: acpc stopped before it finished", 5).await?;
    assert_screen(&pty, "partial answer");
    assert_screen(
        &pty,
        "main no longer has this conversation and continues with an excerpt of the conversation",
    );
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn a_resumed_session_says_no_answer_only_for_silent_turns() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    let [answered, silent] = [Uuid::new_v4(), Uuid::new_v4()];
    let events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "first question", "turn_id": answered}),
        agent_update(&json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": "a real answer"},
        })),
        json!({"kind": "prompt_finished", "turn_id": answered}),
        json!({"kind": "prompt_submitted", "text": "second question", "turn_id": silent}),
        json!({"kind": "prompt_finished", "turn_id": silent}),
    ];
    let session_id = Uuid::new_v4().to_string();
    insert_seed(&world.data_dir, &session_id, &cwd, now_ms(), events).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "No answer", 10).await?;
    let screen = pty.screen_text();
    assert_eq!(screen.matches("No answer").count(), 1, "{screen}");
    let place = |text: &str| screen.find(text);
    assert!(place("second question") < place("No answer"), "{screen}");
    assert_screen(&pty, "a real answer");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
