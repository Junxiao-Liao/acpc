use super::support::*;

pub fn steering_variant_scenario(
    world: &AcpcWorld,
    marker: &Path,
    variant: SteerTransport,
) -> Scenario {
    let mut scenario = match variant {
        SteerTransport::PromptsV1 => versioned_scenario(world, Scenario::v1()),
        _ => base_scenario(world),
    };
    scenario.attach = Some(AttachScript {
        expect_session_id: Some("sess-single".into()),
        steps: vec![
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            finish(),
        ],
        ..AttachScript::default()
    });
    let dispatched = Step::WriteFile {
        path: marker.display().to_string(),
        content: "dispatched".into(),
    };
    match variant {
        SteerTransport::Native => {
            scenario.capabilities.mid_turn_steer = true;
            scenario.steer.accept = true;
            scenario.prompts = vec![
                PromptScript {
                    expect_text: Some("slow steer".into()),
                    ack: None,
                    steps: vec![
                        dispatched,
                        Step::WaitSteer { count: Some(1) },
                        Step::Delay { ms: 1500 },
                        text("steer-echo:mid correction"),
                        finish(),
                    ],
                },
                echo_script(),
            ];
        }
        _ => {
            scenario.capabilities.mid_turn_prompts = true;
            let gate = world.path("steer-prompt-gate");
            scenario.prompts = vec![
                PromptScript {
                    expect_text: Some("slow steer".into()),
                    ack: None,
                    steps: vec![
                        dispatched,
                        Step::WaitFile {
                            path: gate.display().to_string(),
                            timeout_ms: None,
                        },
                        text("steer-echo:mid correction"),
                        finish(),
                    ],
                },
                PromptScript {
                    expect_text: Some("mid correction".into()),
                    ack: None,
                    steps: vec![Step::WriteFile {
                        path: gate.display().to_string(),
                        content: "steered".into(),
                    }],
                },
                echo_script(),
            ];
        }
    }
    scenario.repeat_last_prompt = true;
    scenario
}

fn assert_steered_prompt_joined_active_turn(events: &[(String, Value)]) {
    let submitted = submitted_rows(events);
    assert_eq!(
        submitted.len(),
        13,
        "expected steered turn plus replay filler submissions: {events:?}"
    );
    assert_eq!(
        submitted[0].get("text").and_then(Value::as_str),
        Some("slow steer"),
        "unexpected first submission: {submitted:?}"
    );
    assert_eq!(
        submitted[1].get("text").and_then(Value::as_str),
        Some("mid correction"),
        "unexpected steered submission: {submitted:?}"
    );
    let first_turn = submitted[0].get("turn_id").and_then(Value::as_str);
    assert!(
        first_turn.is_some() && first_turn == submitted[1].get("turn_id").and_then(Value::as_str),
        "steered input did not join the active turn: {submitted:?}"
    );
    assert_eq!(
        submitted[1].get("steered").and_then(Value::as_bool),
        Some(true),
        "steering metadata missing: {submitted:?}"
    );
    let source_turn = submitted[1].get("source_turn_id").and_then(Value::as_str);
    assert!(
        source_turn.is_some() && source_turn != first_turn,
        "steered source queue metadata missing: {submitted:?}"
    );
    let cancelled = events
        .iter()
        .filter(|(kind, _)| kind == "prompt_cancel_requested" || kind == "prompt_cancelled")
        .count();
    assert_eq!(
        cancelled, 0,
        "native steering cancelled the active turn: {events:?}"
    );
}

pub async fn run_mid_turn_steering(variant: SteerTransport) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("steer-turn-active");
    let scenario = steering_variant_scenario(&world, &marker, variant);
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], 80)?;
    wait_screen(&pty, "Type a message", 10).await?;
    settle(800).await;
    pty.write_str("slow steer\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("mid correction\r")?;
    wait_screen(&pty, "mid correction", 2).await?;
    wait_screen(&pty, "steer-echo:mid correction", 6).await?;
    for index in 0..11 {
        let prompt = format!("replay filler {index}");
        pty.write_str(&format!("{prompt}\r"))?;
        wait_screen(&pty, &format!("echo(model-alpha): {prompt}"), 3).await?;
    }
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "Enter resume", 5).await?;
    settle(300).await;
    pty.write(DOWN)?;
    settle(200).await;
    pty.write_str("\r")?;
    settle(1200).await;
    pty.write(b"\x1b[H")?;
    settle(300).await;
    let screen = pty.screen_text();
    assert!(
        screen.contains("slow steer") && screen.contains("mid correction"),
        "native steering turn incomplete after resume replay:\n{screen}"
    );
    assert_eq!(
        screen.matches("› mid correction").count(),
        1,
        "steered user prompt rendered zero times or duplicated after replay:\n{screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mid-turn steering TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("steer-echo:mid correction"),
        "steered reply missing from output"
    );

    let events = session_event_rows(&world.data_dir).await?;
    assert_steered_prompt_joined_active_turn(&events);
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn mid_turn_steering() -> anyhow::Result<()> {
    for variant in [
        SteerTransport::Native,
        SteerTransport::PromptsV2,
        SteerTransport::PromptsV1,
    ] {
        run_mid_turn_steering(variant).await?;
    }
    Ok(())
}
