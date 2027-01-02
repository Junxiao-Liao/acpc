use super::support::*;

#[tokio::test]
async fn mid_turn_cancel_fallback() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("cancel-turn-active");
    let cancelling_was_shown = world.path("cancelling-was-shown");
    let mut scenario = base_scenario(&world);
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("slow cancel".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: marker.display().to_string(),
                    content: "dispatched".into(),
                },
                Step::WaitCancel,
                Step::WaitFile {
                    path: cancelling_was_shown.display().to_string(),
                    timeout_ms: None,
                },
                Step::Finish {
                    stop_reason: Some("cancelled".into()),
                },
            ],
        },
        echo_script(),
    ];
    scenario.repeat_last_prompt = true;
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("slow cancel\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("follow up\r")?;
    wait_screen(&pty, "cancelling", 2).await?;
    std::fs::write(&cancelling_was_shown, "")?;
    wait_screen(&pty, "echo(model-alpha): follow up", 5).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mid-turn fallback TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("echo(model-alpha): follow up"),
        "fallback prompt missing from output"
    );

    let events = session_event_rows(&world.data_dir).await?;
    let kinds: Vec<&str> = events.iter().map(|(kind, _)| kind.as_str()).collect();
    assert!(
        kinds.contains(&"prompt_cancel_requested"),
        "fallback did not request cancellation: {events:?}"
    );
    assert!(
        kinds.contains(&"prompt_cancelled"),
        "fallback cancellation was not persisted: {events:?}"
    );
    let submitted = submitted_rows(&events);
    assert_eq!(
        submitted.len(),
        2,
        "expected original plus fallback submissions: {events:?}"
    );
    assert_ne!(
        submitted[0].get("turn_id").and_then(Value::as_str),
        submitted[1].get("turn_id").and_then(Value::as_str),
        "fallback prompt reused the cancelled turn: {submitted:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}
