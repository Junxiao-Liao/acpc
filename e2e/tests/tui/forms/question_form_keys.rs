use super::support::*;

const TOGGLE_FORM: &[u8] = b"\x06";
const NARROW: (u16, u16) = (60, 20);

fn questions() -> Value {
    json!({
        "type": "object",
        "required": ["question_1", "question_2"],
        "properties": {
            "question_1": {
                "type": "string",
                "title": "Which storage engine should the new session store use? It has to work offline and on all three platforms.",
                "oneOf": [
                    {"const": "sqlite", "title": "SQLite", "description": "One file and no service, works on every platform. Only one writer at a time."},
                    {"const": "postgres", "title": "PostgreSQL", "description": "Needs a running service on every machine that opens a session."},
                    {"const": "files", "title": "Plain files", "description": "Easy to read, slow to search."},
                ],
            },
            "question_1_other": {"type": "string", "title": "Other storage"},
            "question_2": {"type": "string", "title": "Name of the store?"},
            "question_2_note": {"type": "string", "title": "Note for the name"},
            "question_3": {"type": "boolean", "title": "Compress old sessions?"},
            "question_4": {"type": "boolean", "title": "Delete the old store?"},
        },
    })
}

fn seed_form(world: &AcpcWorld, steps_before: Vec<Step>, form: Step) {
    let mut scenario = base_scenario(world);
    scenario.expect_elicitation_capability = Some(true);
    let mut steps = steps_before;
    steps.extend([form, text("form answered"), finish()]);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("ask me".into()),
        ack: None,
        steps,
    }];
    world.seed_fake_harness("main", &scenario);
}

async fn ask(world: &AcpcWorld, (cols, rows): (u16, u16)) -> anyhow::Result<PtySessionHandle> {
    let pty = spawn_sized_tui(world, &[], cols, rows)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("ask me\r")?;
    Ok(pty)
}

async fn finish_session(pty: PtySessionHandle, world: &AcpcWorld) -> anyhow::Result<()> {
    wait_screen(&pty, "form answered", 8).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}

async fn press(pty: &PtySessionHandle, key: &[u8], expected: &str) -> anyhow::Result<()> {
    press_and_wait_for_text(pty, key, expected).await?;
    Ok(())
}

fn row_with(pty: &PtySessionHandle, needle: &str) -> usize {
    let screen = pty.screen_text();
    screen
        .lines()
        .position(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("{needle:?} is not on the screen:\n{screen}"))
}

#[tokio::test]
async fn a_narrow_terminal_shows_the_question_with_its_options_and_true_keys() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let answers = json!({
        "question_1": "postgres",
        "question_2": "sessions",
        "question_2_note": "short",
        "question_4": false,
    });
    seed_form(
        &world,
        vec![text("I need some decisions first.")],
        elicit_step(
            "narrow",
            "Set up the session store\nThe answers are saved in config.toml.",
            questions(),
            "accept",
            Some(answers),
        ),
    );
    let pty = ask(&world, NARROW).await?;
    wait_screen(&pty, "Enter choose", 10).await?;
    wait_screen(&pty, "I need some decisions first.", 5).await?;
    assert_eq!(
        row_with(&pty, "Set up the session store") + 2,
        row_with(&pty, "The answers are saved in config.toml."),
        "{}",
        pty.screen_text()
    );
    wait_screen(&pty, "1/4", 5).await?;
    wait_screen(&pty, "▸ 1   SQLite", 5).await?;
    wait_until_early_answers_count().await;

    press(&pty, DOWN, "▸ 2   PostgreSQL").await?;
    press(&pty, DOWN, "▸ 3   Plain files").await?;
    press(&pty, DOWN, "▸ 4   Other: ").await?;
    row_with(
        &pty,
        "Which storage engine should the new session store use?",
    );
    wait_screen(&pty, "work offline and on all three platforms. *", 5).await?;
    wait_screen(&pty, "Enter write · ←→/Tab questions · Esc cancel", 5).await?;
    press(&pty, ENTER, "Enter next · Esc back to options").await?;
    pty.write_str("leveldb")?;
    wait_screen(&pty, "Other: leveldb", 5).await?;
    press(&pty, ESC, "Enter write · ←→/Tab questions · Esc cancel").await?;
    wait_screen(&pty, "4 ✓ Other: leveldb", 5).await?;
    press(&pty, UP, "▸ 3   Plain files").await?;
    press(&pty, UP, "▸ 2   PostgreSQL").await?;
    wait_screen(&pty, "Enter choose · ←→/Tab questions · Esc cancel", 5).await?;
    press(&pty, ENTER, "Name of the store?").await?;
    wait_screen(&pty, "2/4", 5).await?;

    press(&pty, SHIFT_TAB, "2 ✓ PostgreSQL").await?;
    wait_screen(&pty, "1/4", 5).await?;
    press(&pty, DOWN, "▸ 3   Plain files").await?;
    press(&pty, DOWN, "▸ 4   Other: leveldb").await?;
    press(&pty, RIGHT, "Name of the store?").await?;
    pty.write_str("sessions")?;
    press(&pty, DOWN, "▸ Note: ").await?;
    pty.write_str("short")?;
    press(&pty, UP, "Enter next · ←→/Tab questions · Esc cancel").await?;
    press(&pty, ENTER, "Compress old sessions?").await?;
    wait_screen(&pty, "3/4", 5).await?;

    wait_screen(&pty, "1   Yes", 5).await?;
    wait_screen(&pty, "2   No", 5).await?;
    press(&pty, RIGHT, "Delete the old store?").await?;
    wait_screen(&pty, "4/4", 5).await?;
    press(&pty, LEFT, "Compress old sessions?").await?;
    press(&pty, TAB, "Delete the old store?").await?;
    press(&pty, DOWN, "▸ 2   No").await?;
    press(&pty, ENTER, "Review answers").await?;

    wait_screen(&pty, "1 question has no answer.", 5).await?;
    wait_screen(&pty, "Compress old sessions? → (no answer)", 5).await?;
    wait_screen(&pty, "Delete the old store? → No", 5).await?;
    pty.write(ENTER)?;
    finish_session(pty, &world).await
}

#[tokio::test]
async fn a_missing_answer_leads_back_to_its_question() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let answers = json!({"question_1": "files", "question_2": "sessions"});
    seed_form(
        &world,
        Vec::new(),
        elicit_step(
            "missing",
            "Set up the store",
            questions(),
            "accept",
            Some(answers),
        ),
    );
    let pty = ask(&world, NARROW).await?;
    wait_screen(&pty, "Enter choose", 10).await?;
    wait_until_early_answers_count().await;
    press(&pty, b"3", "Name of the store?").await?;
    press(&pty, SHIFT_TAB, "3 ✓ Plain files").await?;
    wait_screen(&pty, "Which storage engine", 5).await?;
    pty.write(SHIFT_TAB)?;
    for expected in [
        "Name of the",
        "Compress old",
        "Delete the old",
        "Review answers",
    ] {
        press(&pty, TAB, expected).await?;
    }
    press(&pty, ENTER, "This question needs an answer").await?;
    wait_screen(&pty, "Name of the store? *", 5).await?;
    pty.write_str("sessions")?;
    wait_screen(&pty, "▸ sessions", 5).await?;
    for expected in ["Compress old", "Delete the old", "Review answers"] {
        press(&pty, TAB, expected).await?;
    }
    pty.write(ENTER)?;
    finish_session(pty, &world).await
}

#[tokio::test]
async fn a_form_waits_while_a_message_is_being_written() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let question_may_come = world.workspace.join("question-may-come");
    seed_form(
        &world,
        vec![
            text("looking at the files"),
            Step::WaitFile {
                path: question_may_come.display().to_string(),
                timeout_ms: Some(20_000),
            },
        ],
        elicit_step(
            "while-typing",
            "About the import",
            json!({
                "type": "object",
                "required": ["question_1"],
                "properties": {
                    "question_1": {"type": "string", "title": "Keep the old sessions?", "enum": ["keep", "delete"]},
                },
            }),
            "accept",
            Some(json!({"question_1": "delete"})),
        ),
    );
    let pty = ask(&world, NARROW).await?;
    wait_screen(&pty, "looking at the files", 10).await?;
    pty.write_str("please ")?;
    wait_screen(&pty, "please", 5).await?;
    std::fs::write(&question_may_come, "")?;
    wait_screen(&pty, "Ctrl+F answer · About the import", 5).await?;
    pty.write_str("take 2 days")?;
    wait_screen(&pty, "please take 2 days", 5).await?;
    assert!(!pty.screen_text().contains("Keep the old sessions?"));

    press(&pty, TOGGLE_FORM, "Keep the old sessions?").await?;
    click_right_of(&pty, "2   delete")?;
    press(&pty, DOWN, "▸ 2   delete").await?;
    assert_screen(&pty, "Keep the old sessions?");
    click_text(&pty, "2   delete")?;
    wait_screen(&pty, "form answered", 8).await?;
    wait_screen(&pty, "please take 2 days", 5).await?;
    wait_screen_clear(&pty, &["working"], 5).await?;
    pty.write(CTRL_C)?;
    wait_screen_clear(&pty, &["please take 2 days"], 5).await?;
    finish_session(pty, &world).await
}

fn seed_one_question(world: &AcpcWorld) {
    let schema = json!({
        "type": "object",
        "required": ["question_1"],
        "properties": {
            "question_1": {"type": "string", "title": "Keep the old sessions?", "enum": ["delete", "keep"]},
        },
    });
    let answer = json!({"question_1": "keep"});
    seed_form(
        world,
        Vec::new(),
        elicit_step("one", "About the import", schema, "accept", Some(answer)),
    );
}

#[tokio::test]
async fn a_key_that_is_held_down_never_submits_a_form() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_one_question(&world);
    let pty = ask(&world, NARROW).await?;
    hold_key_until_seen_repeatedly(&pty, ENTER, "Keep the old sessions?").await?;
    wait_until_early_answers_count().await;
    press(&pty, DOWN, "▸ 2   keep").await?;
    pty.write(ENTER)?;
    finish_session(pty, &world).await
}

#[tokio::test]
async fn a_number_marks_an_answer_and_enter_sends_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_one_question(&world);
    let pty = ask(&world, NARROW).await?;
    wait_screen(&pty, "Keep the old sessions?", 10).await?;
    wait_until_early_answers_count().await;
    press(&pty, b"1", "▸ 1 ✓ delete").await?;
    press(&pty, b"2", "▸ 2 ✓ keep").await?;
    press(&pty, b"1", "▸ 1 ✓ delete").await?;
    press(&pty, b"2", "▸ 2 ✓ keep").await?;
    pty.write(ENTER)?;
    finish_session(pty, &world).await
}

#[tokio::test]
async fn typing_on_the_row_of_the_own_answer_writes_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let schema = json!({
        "type": "object",
        "required": ["question_1"],
        "properties": {
            "question_1": {"type": "string", "title": "Which database?", "enum": ["sqlite", "postgres"]},
            "question_1_other": {"type": "string", "title": "Other"},
            "question_1_note": {"type": "string", "title": "Note"},
        },
    });
    let answer = json!({"question_1_other": "2nd node"});
    seed_form(
        &world,
        Vec::new(),
        elicit_step("own", "Storage", schema, "accept", Some(answer)),
    );
    let pty = ask(&world, NARROW).await?;
    wait_screen(&pty, "Which database?", 10).await?;
    wait_until_early_answers_count().await;
    press(&pty, DOWN, "▸ 2   postgres").await?;
    press(&pty, DOWN, "▸ 3   Other: ").await?;
    pty.write_str("2nd node")?;
    wait_screen(&pty, "Other: 2nd node", 5).await?;
    pty.write(ENTER)?;
    finish_session(pty, &world).await
}

#[tokio::test]
async fn a_form_without_fields_is_accepted_or_declined() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_form(
        &world,
        Vec::new(),
        elicit_step(
            "confirm",
            "Start the migration now?",
            json!({"type": "object", "properties": {}}),
            "accept",
            Some(json!({})),
        ),
    );
    let pty = ask(&world, NARROW).await?;
    wait_screen(&pty, "Start the migration now?", 10).await?;
    wait_screen(&pty, "Enter submit · Ctrl+D decline · Esc cancel", 5).await?;
    wait_until_early_answers_count().await;
    pty.write(ENTER)?;
    finish_session(pty, &world).await
}
