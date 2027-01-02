use super::support::*;

const WARNING: &str = "Usage limit nearly reached — resets at 18:00";
const FAILURE: &str = "Provider refused the request";

fn notice(severity: &str, title: &str, description: Option<&str>) -> Step {
    Step::Notice {
        severity: severity.into(),
        title: title.into(),
        description: description.map(Into::into),
    }
}

fn prompt(expected: &str, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: Some(expected.into()),
        ack: None,
        steps,
    }
}

#[tokio::test]
async fn warnings_of_the_lead_agent_are_shown_once_in_the_conversation() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world);
    let usage_warning = || {
        notice(
            "warning",
            "Usage limit nearly reached",
            Some("resets at 18:00"),
        )
    };
    scenario.prompts = vec![
        prompt(
            "warn me",
            vec![
                notice("info", "Checked for updates", None),
                usage_warning(),
                usage_warning(),
                text("answer after the warning"),
                finish(),
            ],
        ),
        prompt(
            "fail for me",
            vec![
                notice("error", FAILURE, None),
                Step::Finish {
                    stop_reason: Some("refusal".into()),
                },
            ],
        ),
    ];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_line(&pty, "warn me").await?;
    wait_screen(&pty, "answer after the warning", 8).await?;
    let screen = pty.screen_text();
    assert_eq!(screen.matches(WARNING).count(), 1, "{screen}");
    assert!(!screen.contains("Checked for updates"), "{screen}");

    type_line(&pty, "fail for me").await?;
    wait_screen(&pty, "Turn failed", 8).await?;
    let screen = pty.screen_text();
    assert_eq!(screen.matches(FAILURE).count(), 1, "{screen}");

    exit_success(pty, "lead notices TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn plain_mode_prints_warnings_beside_the_answer() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world);
    scenario.prompts = vec![prompt(
        "warn me",
        vec![
            notice("info", "Checked for updates", None),
            notice(
                "warning",
                "Usage limit nearly reached",
                Some("resets at 18:00"),
            ),
            text("answer after the warning"),
            finish(),
        ],
    )];
    world.seed_fake_harness("main", &scenario);
    let completed = world.prompt("main", "warn me").await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout.trim(), "answer after the warning");
    let warnings: Vec<&str> = completed
        .stderr
        .lines()
        .filter(|line| line.contains("Usage limit"))
        .collect();
    assert_eq!(warnings, [format!("Warning: {WARNING}")]);
    assert!(!completed.stderr.contains("Checked for updates"));
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn the_end_of_an_idle_harness_is_shown_when_it_happens() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("end-the-harness");
    let mut scenario = pty_mock_scenario(&world);
    scenario.prompts = vec![prompt(
        "hello",
        vec![
            text("an answer"),
            finish(),
            Step::WaitFile {
                path: gate.display().to_string(),
                timeout_ms: Some(20_000),
            },
            Step::Stderr {
                text: "last words of the harness".into(),
            },
            Step::Exit { code: 0 },
        ],
    )];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "hello").await?;
    wait_screen(&pty, "an answer", 8).await?;
    wait_screen_clear(&pty, &["working"], 5).await?;
    wait_screen(&pty, COMPOSER, 5).await?;
    std::fs::write(&gate, "")?;
    wait_screen(&pty, "The harness disconnected", 3).await?;
    exit_success(pty, "ended harness TUI").await?;
    let errors = acpc_e2e::db_fixtures::logged_errors(&world.data_dir).await?;
    let loss = errors
        .iter()
        .find(|error| error["event"] == "idle_harness_disconnected")
        .unwrap_or_else(|| panic!("the end of the harness is not logged: {errors:?}"));
    let message = "idle harness disconnected: harness_lost";
    assert_eq!(loss["message"], message, "{loss}");
    assert!(
        !loss.to_string().contains("last words"),
        "the words of the harness are in the log database: {loss}"
    );
    Ok(())
}
