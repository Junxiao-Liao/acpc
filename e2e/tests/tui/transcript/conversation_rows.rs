use acpc_e2e::fake_acp_spec::{ElicitStep, PermissionStep};

use super::support::*;

const PLAN: [(&str, &str); 3] = [
    ("Read the parser", "completed"),
    ("Keep quoted text together", "in_progress"),
    ("Run the tests", "pending"),
];

fn plan(steps: &[(&str, &str)]) -> Step {
    let entries: Vec<_> = steps
        .iter()
        .map(
            |(content, status)| json!({"content": content, "status": status, "priority": "medium"}),
        )
        .collect();
    Step::Update {
        update: json!({
            "sessionUpdate": "plan_update",
            "plan": {"type": "items", "planId": "plan-1", "entries": entries},
        }),
    }
}

fn prompt(expected: &str, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: Some(expected.into()),
        ack: None,
        steps,
    }
}

fn answers(world: &AcpcWorld, prompts: Vec<PromptScript>) -> Scenario {
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = prompts;
    scenario
}

#[tokio::test]
async fn the_plan_of_the_lead_is_shown_once_with_its_progress() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let first = [(PLAN[0].0, "in_progress"), (PLAN[1].0, "pending"), PLAN[2]];
    let steps = vec![
        plan(&first),
        plan(&PLAN),
        text("One step is left."),
        finish(),
    ];
    let scenario = answers(&world, vec![prompt("fix the parser", steps)]);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "fix the parser").await?;
    wait_screen(&pty, "One step is left.", 10).await?;
    let screen = pty.screen_text();
    for (step, _) in PLAN {
        assert_eq!(screen.matches(step).count(), 1, "{step}:\n{screen}");
    }
    assert_eq!(screen.matches("Plan 1/3").count(), 1, "{screen}");
    exit_success(pty, "plan TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn prompts_that_wait_stand_below_the_running_answer() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let finish_file = world.path("finish-turn");
    let slow = vec![
        text("first words"),
        Step::WaitFile {
            path: finish_file.display().to_string(),
            timeout_ms: Some(20_000),
        },
        text(" and the last words"),
        finish(),
    ];
    let mut scenario = answers(
        &world,
        vec![
            prompt("begin", slow),
            echo_prompt_script(),
            echo_prompt_script(),
        ],
    );
    scenario.capabilities.mid_turn_prompts = false;
    scenario.capabilities.mid_turn_steer = false;
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "begin").await?;
    wait_screen(&pty, "first words", 10).await?;
    type_line(&pty, "/deep-research which parser is fastest").await?;
    wait_screen(&pty, "1 queued", 5).await?;
    std::fs::write(&finish_file, "")?;
    wait_screen(&pty, "and the last words", 10).await?;
    wait_screen_clear(&pty, &["1 queued"], 10).await?;
    let screen = pty.screen_text();
    let place = |words: &str| {
        screen
            .find(words)
            .unwrap_or_else(|| panic!("{words}:\n{screen}"))
    };
    assert!(
        place("and the last words") < place("which parser is fastest"),
        "{screen}"
    );
    exit_tui(&pty).await?;
    Ok(())
}

#[tokio::test]
async fn long_words_move_to_the_next_line_whole() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let title = "Rearrange the configuration of every registered harness before \
        synchronisation begins";
    let steps = vec![
        Step::Update {
            update: json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "call-1",
                "title": title,
                "kind": "edit",
                "status": "completed",
            }),
        },
        text("Everything is arranged."),
        finish(),
    ];
    let scenario = answers(&world, vec![prompt("arrange", steps)]);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_sized_tui(&world, 60, 20)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "arrange").await?;
    wait_screen(&pty, "Everything is arranged.", 10).await?;
    assert_screen(&pty, "✓ Rearrange the configuration");
    assert_screen_absent(&pty, "synchronisation");
    pty.write(ALT_T)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "synchronisation", 5).await?;
    for word in title.split_whitespace() {
        assert_screen(&pty, word);
    }
    exit_success(pty, "long title TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_turn_without_an_answer_says_so() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let silent = prompt("say nothing", vec![finish()]);
    let scenario = answers(
        &world,
        vec![silent, prompt("say hello", vec![text("Hello."), finish()])],
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "say nothing").await?;
    wait_screen(&pty, "No answer", 10).await?;
    type_line(&pty, "say hello").await?;
    wait_screen(&pty, "Hello.", 10).await?;
    assert_eq!(pty.screen_text().matches("No answer").count(), 1);
    exit_success(pty, "silent turn TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

async fn assert_text_after_question_stands_alone(
    question: Step,
    shown: &str,
    answer: &[&[u8]],
    record: &str,
) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let steps = vec![
        text("I have to ask first."),
        question,
        text("The question is answered."),
        finish(),
    ];
    let scenario = answers(&world, vec![prompt("run the tests", steps)]);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "run the tests").await?;
    wait_screen(&pty, shown, 10).await?;
    for key in answer {
        settle(500).await;
        pty.write(key)?;
    }
    wait_screen(&pty, "The question is answered.", 10).await?;
    let screen = pty.screen_text();
    let rows: Vec<&str> = screen.lines().map(str::trim).collect();
    let row = |text: &str| rows.iter().position(|row| row.starts_with(text));
    let order = ["I have to ask first.", record, "The question is answered."].map(row);
    assert!(
        order.iter().all(Option::is_some) && order.is_sorted(),
        "{screen}"
    );
    exit_success(pty, "question TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn text_after_an_approval_is_a_message_of_its_own() -> anyhow::Result<()> {
    let approval = Step::Permission(PermissionStep {
        id: "run".into(),
        title: "Run the tests".into(),
        expect_outcome: Some("selected".into()),
        ..PermissionStep::default()
    });
    assert_text_after_question_stands_alone(approval, "Approval needed", &[ENTER], "· Allowed once")
        .await
}

#[tokio::test]
async fn text_after_a_form_is_a_message_of_its_own() -> anyhow::Result<()> {
    let form = Step::Elicit(ElicitStep {
        id: "store".into(),
        mode: "form".into(),
        message: "Configure the store".into(),
        requested_schema: Some(json!({
            "type": "object",
            "properties": {
                "engine": {"type": "string", "title": "Which engine?", "enum": ["sqlite", "files"]}
            }
        })),
        expect_action: Some("cancel".into()),
        ..ElicitStep::default()
    });
    assert_text_after_question_stands_alone(form, "Which engine?", &[ESC, ENTER], "· Cancelled · ")
        .await
}

#[tokio::test]
async fn a_crash_of_the_harness_is_explained_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let crash = vec![
        text("I begin."),
        Step::Stderr {
            text: "error: out of memory".into(),
        },
        Step::Exit { code: 101 },
    ];
    let scenario = answers(&world, vec![prompt("run the tests", crash)]);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "run the tests").await?;
    wait_screen(&pty, "Turn failed: error: out of memory", 10).await?;
    settle(500).await;
    pty.write_str("run them again")?;
    wait_screen(&pty, "run them again", 5).await?;
    let screen = pty.screen_text();
    assert_eq!(screen.matches("out of memory").count(), 1, "{screen}");
    exit_success(pty, "crashed harness TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_cancelled_turn_leaves_no_tool_running() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let begun_call = Step::Update {
        update: json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-1",
            "title": "Run the tests",
            "status": "in_progress",
        }),
    };
    let steps = vec![
        begun_call,
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ];
    let scenario = answers(&world, vec![prompt("check it", steps)]);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "check it").await?;
    wait_screen(&pty, "● Run the tests  running", 10).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Turn cancelled", 10).await?;
    assert_screen(&pty, "⊘ Run the tests  cancelled");
    exit_success(pty, "cancelled tool TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn the_state_of_a_long_command_stands_after_the_command() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let command = format!(
        "cargo test --package command-line {}last_word",
        "--quiet ".repeat(12)
    );
    let begun_call = Step::Update {
        update: json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "call-1",
            "title": "Run the tests",
            "kind": "execute",
            "status": "in_progress",
            "rawInput": { "command": command },
        }),
    };
    let steps = vec![begun_call, Step::WaitCancel];
    world.seed_fake_harness("main", &answers(&world, vec![prompt("check it", steps)]));
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "check it").await?;
    wait_screen(&pty, "● $ cargo test --package command-line", 10).await?;
    wait_screen(&pty, "…  running", 5).await?;
    pty.write(ALT_T)?;
    pty.write(ENTER)?;
    wait_screen(&pty, "last_word  running", 5).await?;
    pty.write(ESC)?;
    settle(300).await;
    pty.write(ESC)?;
    wait_screen(&pty, "Turn cancelled", 10).await?;
    exit_success(pty, "long command TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
