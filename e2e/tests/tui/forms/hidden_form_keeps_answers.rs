use super::structured_form::structured_form_schema;
use super::support::*;

const TOGGLE_FORM: &[u8] = b"\x06";
const FORM_TITLE: &str = "ACP v2 Structured Form";
const HIDDEN_FORM_BADGE: &str = "[form 1]";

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
    wait_screen(pty, HIDDEN_FORM_BADGE, 5).await?;
    wait_screen_clear(pty, &[FORM_TITLE], 5).await?;
    settle(400).await;
    assert!(
        !pty.screen_text().contains(FORM_TITLE),
        "a hidden form reopened by itself:\n{}",
        pty.screen_text()
    );
    pty.write(TOGGLE_FORM)?;
    wait_screen(pty, FORM_TITLE, 5).await?;
    let screen = pty.screen_text();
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
    wait_screen(&pty, FORM_TITLE, 8).await?;
    settle(300).await;
    pty.write_str("billing")?;
    wait_screen(&pty, "billing", 5).await?;

    click_text(&pty, "Ctrl+F hide")?;
    reopen_with_typed_answer(&pty).await?;
    pty.write(TOGGLE_FORM)?;
    reopen_with_typed_answer(&pty).await?;
    pty.write(CTRL_C)?;
    reopen_with_typed_answer(&pty).await?;

    settle(300).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "form accepted", 6).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}
