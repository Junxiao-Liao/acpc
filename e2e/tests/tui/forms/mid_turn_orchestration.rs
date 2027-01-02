use super::support::*;

#[tokio::test]
async fn mid_turn_orchestration() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("orch-steer-turn-active");
    let correction_was_shown = world.path("correction-was-shown");
    let mut lead = base_scenario(&world);
    lead.capabilities.mid_turn_steer = true;
    lead.capabilities.system_prompt = true;
    lead.steer.accept = true;
    lead.session_id = "sess-lead".into();
    lead.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::ExpectPromptContains {
                text: "slow steer".into(),
            },
            Step::WriteFile {
                path: marker.display().to_string(),
                content: "dispatched".into(),
            },
            Step::WaitSteer { count: Some(1) },
            Step::WaitFile {
                path: correction_was_shown.display().to_string(),
                timeout_ms: None,
            },
            text("steer-echo:mid correction"),
            finish(),
        ],
    }];
    world.seed_fake_harness_as("lead", &lead, false);
    let worker = base_scenario(&world);
    world.seed_fake_harness_as("worker", &worker, false);

    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ],
        ROWS,
    )?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("slow steer\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("mid correction\r")?;
    wait_screen(&pty, "› mid correction", 2).await?;
    std::fs::write(&correction_was_shown, "")?;
    wait_screen(&pty, "steer-echo:mid correction", 6).await?;
    wait_screen(&pty, COMPOSER, 4).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "orchestrated mid-turn steering TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("steer-echo:mid correction"),
        "orchestrated steered reply missing from output"
    );

    let events = session_event_rows(&world.data_dir).await?;
    let submitted = submitted_rows(&events);
    assert_eq!(
        submitted.len(),
        2,
        "expected original plus steered submissions: {events:?}"
    );
    let first_turn = submitted[0].get("turn_id").and_then(Value::as_str);
    assert!(
        first_turn.is_some() && first_turn == submitted[1].get("turn_id").and_then(Value::as_str),
        "orchestrated steering did not join the active turn: {submitted:?}"
    );
    assert_eq!(
        submitted[1].get("steered").and_then(Value::as_bool),
        Some(true),
        "orchestrated steering metadata missing: {submitted:?}"
    );
    let cancelled = events
        .iter()
        .filter(|(kind, _)| kind == "prompt_cancel_requested" || kind == "prompt_cancelled")
        .count();
    assert_eq!(
        cancelled, 0,
        "orchestrated native steering cancelled the active turn: {events:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}
