use super::structured_form::structured_form_schema;
use super::support::*;

const TOGGLE_FORM: &[u8] = b"\x06";
const OPEN_FORM: &str = "Ctrl+F hide";
const HIDDEN_FORM: &str = "Ctrl+F answer";
const DRAFT: &str = "unsent";

fn deployment_form_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = base_scenario(world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("form test".into()),
        ack: None,
        steps: vec![
            elicit_step(
                "pty-form",
                "Deployment details",
                structured_form_schema(),
                "accept",
                Some(json!({
                    "a_text": "billing",
                    "b_number": 2,
                    "c_bool": true,
                    "d_enum": "small",
                })),
            ),
            text("form accepted"),
            finish(),
        ],
    }];
    scenario
}

async fn reopen_with_typed_answer(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, HIDDEN_FORM, 5).await?;
    wait_screen_clear(pty, &[OPEN_FORM], 5).await?;
    for changed in [
        type_into_composer(pty, DRAFT).await?,
        press_and_wait_until_gone(pty, &b"\x7f".repeat(DRAFT.len()), DRAFT).await?,
    ] {
        assert!(
            !changed.contains(OPEN_FORM),
            "a hidden form reopened by itself:\n{changed}"
        );
    }
    let screen = press_and_wait_for_text(pty, TOGGLE_FORM, OPEN_FORM).await?;
    assert!(
        screen.contains("billing"),
        "hiding the form dropped the typed answer:\n{screen}"
    );
    Ok(())
}

#[tokio::test]
async fn hidden_form_keeps_its_typed_answers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &deployment_form_scenario(&world));
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("form test\r")?;
    wait_screen(&pty, OPEN_FORM, 8).await?;
    pty.write_str("billing")?;
    wait_screen(&pty, "billing", 5).await?;

    click_text(&pty, "Ctrl+F hide")?;
    reopen_with_typed_answer(&pty).await?;
    pty.write(TOGGLE_FORM)?;
    reopen_with_typed_answer(&pty).await?;
    pty.write(CTRL_C)?;
    reopen_with_typed_answer(&pty).await?;

    pty.write(ENTER)?;
    wait_screen(&pty, "form accepted", 6).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_question_that_came_behind_a_screen_opens_when_the_screen_closes() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let question_may_come = world.path("question-may-come");
    let mut scenario = deployment_form_scenario(&world);
    scenario.prompts[0].steps.insert(
        0,
        Step::WaitFile {
            path: question_may_come.display().to_string(),
            timeout_ms: Some(20_000),
        },
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("form test\r")?;
    wait_screen(&pty, "working", 8).await?;
    pty.write_str("/help\r")?;
    wait_screen(&pty, "Esc close", 5).await?;
    std::fs::write(&question_may_come, "")?;
    wait_screen(&pty, "Question waiting", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, OPEN_FORM, 5).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "question behind a screen exited with {:?}",
        outcome.status
    );
    Ok(())
}
