use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{ElicitStep, FakeVersion, PromptScript, Step, finish, text};
use acpc_e2e::pty::PtySession;
use serde_json::json;

#[tokio::test]
async fn question_tabs_do_not_take_focus_from_note_editor() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("choose implementation".into()),
        ack: None,
        steps: vec![
            Step::Elicit(ElicitStep {
                id: "fixture-questions".into(),
                mode: "form".into(),
                message: "Configure the implementation".into(),
                requested_schema: Some(json!({
                    "type":"object",
                    "properties": {
                        "question_1": {"type":"string", "title":"Which storage engine?", "enum":["sqlite","postgres"]},
                        "question_1_note": {"type":"string", "title":"Storage note"},
                        "question_2": {"type":"string", "title":"Which target platform?", "enum":["linux","windows"]}
                    },
                    "required":["question_1","question_2"]
                })),
                expect_action: Some("accept".into()),
                expect_content: Some(
                    json!({"question_1":"postgres", "question_1_note":"prefer WAL", "question_2":"linux"}),
                ),
                ..ElicitStep::default()
            }),
            text("implementation confirmed"),
            finish(),
        ],
    }];
    world.seed_fake_harness("fixture", &scenario);
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &["--data-dir".into(), world.data_dir.display().to_string()],
        &[],
        &world.workspace,
        80,
        36,
    )?;
    pty.wait_for_text("Type a message", 10).await?;
    pty.write_str("choose implementation\r")?;
    pty.wait_for_text("Which storage engine?", 10).await?;
    pty.write_str("\t")?;
    pty.wait_for_text("Which target platform?", 5).await?;
    pty.write_str("\x1b[Z")?;
    pty.wait_for_text("Which storage engine?", 5).await?;
    pty.write_str("\x1b[C")?;
    pty.wait_for_text("Which target platform?", 5).await?;
    pty.write_str("\x1b[D")?;
    pty.wait_for_text("Which storage engine?", 5).await?;
    pty.write_str("n")?;
    pty.wait_for_text("▸   Note:", 5).await?;
    assert!(pty.screen_text().contains("Which storage engine?"));
    pty.write_str("WAL\x1b[H\x1b[C\x1b[D\tprefer ")?;
    pty.wait_for_text("▸   Note: prefer WAL", 5).await?;
    assert!(pty.screen_text().contains("Which storage engine?"));
    pty.write_str("\x1b[A")?;
    pty.wait_for_text("Enter choose", 5).await?;
    pty.write_str("2")?;
    pty.wait_for_text("Which target platform?", 5).await?;
    pty.write_str("1")?;
    pty.wait_for_text("Review answers", 5).await?;
    assert!(
        pty.screen_text().contains("prefer WAL"),
        "missing draft in review: {}",
        pty.screen_text()
    );
    pty.write_str("\r")?;
    if pty
        .wait_for_text("implementation confirmed", 1)
        .await
        .is_err()
    {
        assert!(pty.screen_text().contains("Review answers"));
        pty.write_str("\r")?;
        pty.wait_for_text("implementation confirmed", 5).await?;
    }
    pty.wait_for_text("Type a message", 5).await?;
    pty.write(b"\x03")?;
    pty.wait_for_text("Ctrl+C again to exit", 5).await?;
    pty.write(b"\x03")?;
    assert!(pty.wait_exit(5).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}
