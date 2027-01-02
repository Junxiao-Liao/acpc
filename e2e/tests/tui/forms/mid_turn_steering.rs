use super::support::*;
use acpc_e2e::tui_support::HOME;

const CORRECTION_WAS_SHOWN: &str = "correction-was-shown";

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
                        Step::WaitFile {
                            path: world.path(CORRECTION_WAS_SHOWN).display().to_string(),
                            timeout_ms: None,
                        },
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

async fn check_steered_turn_is_shown_once(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(HOME)?;
    let screen = wait_until_screen(pty, "the steered turn from its start", |screen| {
        screen.contains("› slow steer") && screen.contains("steer-echo:mid correction")
    })
    .await?;
    assert_eq!(
        screen.matches("› mid correction").count(),
        1,
        "steered user prompt rendered zero times or duplicated after replay:\n{screen}"
    );
    Ok(())
}

async fn check_steered_turn_after_a_restart(world: &AcpcWorld) -> anyhow::Result<()> {
    let pty = spawn_tui(world, &["--continue"], 80)?;
    wait_screen(&pty, "echo(model-alpha): replay filler 10", 15).await?;
    wait_screen(&pty, COMPOSER, 15).await?;
    check_steered_turn_is_shown_once(&pty).await?;
    exit_tui(&pty).await?;
    let status = pty.wait_exit(10).await?.status;
    assert!(status.success(), "continued TUI exited with {status:?}");
    Ok(())
}

pub async fn run_mid_turn_steering(variant: SteerTransport) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("steer-turn-active");
    let scenario = steering_variant_scenario(&world, &marker, variant);
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], 80)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("slow steer\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("mid correction\r")?;
    wait_screen(&pty, "› mid correction", 2).await?;
    std::fs::write(world.path(CORRECTION_WAS_SHOWN), "")?;
    wait_screen(&pty, "steer-echo:mid correction", 6).await?;
    wait_screen(&pty, COMPOSER, 6).await?;
    for index in 0..11 {
        let prompt = format!("replay filler {index}");
        send_and_wait_for_the_end(&pty, &prompt, &format!("echo(model-alpha): {prompt}")).await?;
    }
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "Enter open", 5).await?;
    wait_for_marked_row(&pty, "slow steer").await?;
    press_and_wait_until_gone(&pty, ENTER, "Enter open").await?;
    check_steered_turn_is_shown_once(&pty).await?;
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

    check_steered_turn_after_a_restart(&world).await?;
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
