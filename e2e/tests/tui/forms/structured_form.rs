use super::support::*;

pub fn structured_form_schema() -> Value {
    json!({
        "type": "object",
        "required": ["a_text", "b_number", "c_bool", "d_enum"],
        "properties": {
            "a_text": {"type": "string", "title": "Service", "minLength": 3},
            "b_number": {"type": "integer", "title": "Replicas", "minimum": 1, "maximum": 5, "default": 2},
            "c_bool": {"type": "boolean", "title": "Enabled", "default": true},
            "d_enum": {
                "type": "string",
                "title": "Tier",
                "default": "small",
                "oneOf": [
                    {"const": "small", "title": "Small"},
                    {"const": "large", "title": "Large"},
                ],
            },
        },
    })
}

#[tokio::test]
async fn structured_form() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = base_scenario(&world);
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
                Some(json!({"a_text": "abc", "b_number": 2, "c_bool": false, "d_enum": "large"})),
            ),
            text("form:abc:2:false:large"),
            finish(),
        ],
    }];
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("form test\r")?;
    wait_screen(&pty, "Deployment details", 8).await?;
    pty.write(b"\x06")?;
    wait_screen(&pty, "Ctrl+F answer", 5).await?;
    pty.write(b"\x06")?;
    wait_screen(&pty, "Ctrl+F hide", 5).await?;
    let screen = pty.screen_text();
    for needle in ["Service*", "Replicas*", "Enabled*", "Tier*"] {
        assert!(
            screen.contains(needle),
            "typed form field {needle} missing:\n{screen}"
        );
    }
    for needle in ["2", "‹ Yes ›", "‹ Small ›"] {
        assert!(
            screen.contains(needle),
            "schema default {needle} missing:\n{screen}"
        );
    }
    pty.write_str("\r")?;
    wait_screen(&pty, "Service needs an answer", 5).await?;
    pty.write_str("ab")?;
    wait_screen(&pty, "Service*   ab", 5).await?;
    pty.write_str("\r")?;
    wait_screen(
        &pty,
        "The answer does not fit the question, which is still open",
        5,
    )
    .await?;
    for (key, shown) in [
        (b"c".as_slice(), "Service*   abc"),
        (DOWN, "▸ Replicas*"),
        (DOWN, "▸ Enabled*"),
        (b" ", "‹ No ›"),
        (DOWN, "▸ Tier*"),
        (RIGHT, "‹ Large ›"),
    ] {
        pty.write(key)?;
        wait_screen(&pty, shown, 5).await?;
    }
    let screen = pty.screen_text();
    assert!(
        screen.contains("‹ No ›") && screen.contains("‹ Large ›"),
        "boolean/enum controls did not update:\n{screen}"
    );
    pty.write_str("\r")?;
    wait_screen(&pty, "form:abc:2:false:large", 6).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "structured form TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("form:abc:2:false:large"),
        "accepted form answer missing from output"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_long_question_and_its_answer_stay_together_in_the_conversation() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let question = "Which storage engine should the new session store use? It has to work offline, on all three platforms and without a service.";
    let schema = json!({
        "type": "object",
        "required": ["engine"],
        "properties": {
            "engine": {
                "type": "string",
                "title": question,
                "oneOf": [
                    {"const": "sqlite", "title": "SQLite"},
                    {"const": "files", "title": "Plain files"},
                ],
            },
        },
    });
    let mut scenario = base_scenario(&world);
    scenario.expect_elicitation_capability = Some(true);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            elicit_step("engine-form", "Session store", schema, "accept", None),
            text("The store is chosen."),
            finish(),
        ],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("choose\r")?;
    wait_screen(&pty, "Plain files", 8).await?;
    wait_until_early_answers_count().await;
    press_and_wait_for_text(&pty, b"2", "▸ 2 ✓ Plain files").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "The store is chosen.", 8).await?;
    let screen = pty.screen_text();
    let rows = screen
        .lines()
        .skip_while(|row| !row.contains("Q&A · Session store"))
        .skip(1)
        .take(2)
        .collect::<Vec<_>>();
    let start = |row: &str| row.chars().take_while(|letter| *letter == ' ').count();
    assert_eq!(rows.len(), 2, "{screen}");
    assert_eq!(start(rows[0]), start(rows[1]), "{screen}");
    assert!(rows[1].contains("service. Plain files"), "{screen}");
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}
