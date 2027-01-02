use super::support::*;
use acpc_e2e::fake_acp_spec::RpcErrorSpec;

const OPEN_ELSEWHERE: &str = "open in another acpc";

async fn seed_session_of_stopped_harness(world: &AcpcWorld) -> anyhow::Result<PathBuf> {
    let gate = world.path("end-the-start");
    world.seed_fake_harness_as("gone", &ends_once_file_exists(&gate, 7), false);
    let events = vec![
        json!({"kind": "session_created"}),
        json!({
            "kind": "harness_bound",
            "harness_id": "gone",
            "native_session_id": "sess-gone",
            "cwd": canonical_workspace(world),
        }),
        json!({"kind": "prompt_submitted", "text": "work of another agent"}),
    ];
    let id = Uuid::new_v4().to_string();
    let workspace = canonical_workspace(world);
    insert_seed(&world.data_dir, &id, &workspace, now_ms(), events).await?;
    Ok(gate)
}

fn gated(world: &AcpcWorld) -> (Scenario, PathBuf) {
    let gate = world.path("answer-the-resume");
    let mut scenario = resume_scenario(world);
    if let Some(attach) = scenario.attach.as_mut() {
        attach.steps.insert(
            0,
            Step::WaitFile {
                path: gate.display().to_string(),
                timeout_ms: Some(60_000),
            },
        );
    }
    (scenario, gate)
}

async fn resume_first(pty: &PtySessionHandle, title: &str) -> anyhow::Result<()> {
    pty.write_str("/resume\r")?;
    wait_for_marked_row(pty, title).await?;
    pty.write(ENTER)
}

async fn close(pty: PtySessionHandle) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "TUI exited with {:?}",
        outcome.status
    );
    Ok(())
}

#[tokio::test]
async fn a_cancelled_resume_leaves_the_session_free() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (scenario, gate) = gated(&world);
    world.seed_fake_harness("main", &scenario);
    let workspace = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &workspace, 1, false, false).await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    resume_first(&pty, "question-0").await?;
    wait_screen(&pty, "Opening the session", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Cancelled: Opening the session", 5).await?;
    std::fs::write(&gate, "")?;
    resume_first(&pty, "question-0").await?;
    wait_screen(&pty, "answer-0", 10).await?;
    assert_screen_absent(&pty, OPEN_ELSEWHERE);
    close(pty).await
}

#[tokio::test]
async fn a_failed_resume_keeps_the_open_conversation() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = echo_scenario(&world);
    scenario.prompts.extend(scenario.prompts.clone());
    world.seed_fake_harness("main", &scenario);
    let gate = seed_session_of_stopped_harness(&world).await?;
    std::fs::write(&gate, "")?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("before\r")?;
    wait_screen(&pty, "echo(model-alpha): before", 10).await?;
    wait_screen_clear(&pty, &["working"], 10).await?;
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "· open", 10).await?;
    pty.write_str("another")?;
    wait_screen_clear(&pty, &["· open"], 5).await?;
    wait_for_marked_row(&pty, "work of another agent").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "The session could not start", 15).await?;
    assert_screen(&pty, "code 7");
    assert_screen(&pty, "echo(model-alpha): before");
    pty.write_str("after\r")?;
    wait_screen(&pty, "echo(model-alpha): after", 10).await?;
    close(pty).await
}

#[tokio::test]
async fn a_saved_conversation_is_shown_before_and_without_its_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = echo_scenario(&world);
    scenario.prompts.extend(scenario.prompts.clone());
    world.seed_fake_harness("main", &scenario);
    let gate = seed_session_of_stopped_harness(&world).await?;
    let pty = spawn_tui(&world, &["-c"])?;
    wait_screen(&pty, "› work of another agent", 10).await?;
    assert_screen(&pty, "Opening the session");
    let header = |screen: String| screen.lines().next().unwrap_or_default().to_owned();
    assert!(header(pty.screen_text()).contains("gone"));
    std::fs::write(&gate, "")?;
    wait_screen(&pty, "The session could not start", 15).await?;
    assert_screen(&pty, "› work of another agent");
    assert!(header(pty.screen_text()).contains("gone"));

    std::fs::remove_file(&gate)?;
    pty.write_str("try again\r")?;
    wait_screen(&pty, "◌ try again", 5).await?;
    std::fs::write(&gate, "")?;
    wait_screen_clear(&pty, &["◌ try again"], 10).await?;
    assert_screen(&pty, "▸ try again");

    pty.write(CTRL_C)?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (2)", 5).await?;
    focus_row_down(&pty, "main", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "● main", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;
    pty.write_str("go on elsewhere\r")?;
    wait_screen(&pty, "</earlier_conversation>", 15).await?;
    turn_pages_until_shown(&pty, PAGE_UP, "› work of another agent").await?;
    close(pty).await
}

#[tokio::test]
async fn texts_of_cancelled_starts_come_back_as_typed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = echo_scenario(&world).opens_once_file_exists(&world.path("never-written"));
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("first request\r")?;
    wait_screen(&pty, "◌ first request", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "▸ first request", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "◌ first request", 5).await?;
    pty.write_str("second request\r")?;
    wait_screen(&pty, "2 queued", 5).await?;
    pty.write_str("a draft")?;
    pty.write(ESC)?;
    wait_screen(&pty, "▸ first request", 5).await?;
    let screen = pty.screen_text();
    let position = |text: &str| screen.find(text);
    assert!(position("first request") < position("second request"));
    assert!(position("second request") < position("a draft"));
    close(pty).await
}

#[tokio::test]
async fn a_harness_that_wants_a_login_says_where_to_log_in() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = echo_scenario(&world);
    scenario.session_new_error = Some(RpcErrorSpec {
        code: -32_000,
        message: "Authentication required".into(),
        data: None,
    });
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("keep this\r")?;
    wait_screen(&pty, "Authentication required", 10).await?;
    assert_screen(&pty, "open /connect and press l");
    assert_screen(&pty, "keep this");
    wait_until_a_message_would_be_gone().await;
    assert_screen(&pty, "open /connect and press l");
    close(pty).await
}

#[tokio::test]
async fn a_new_conversation_stops_the_launch_and_returns_what_was_typed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("open-the-session");
    let scenario = echo_scenario(&world).opens_once_file_exists(&gate);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("first request\r")?;
    wait_screen(&pty, "Connecting", 5).await?;
    pty.write_str("second request\r")?;
    wait_screen(&pty, "2 queued", 5).await?;
    pty.write_str("/new\r")?;
    wait_screen_clear(&pty, &["Connecting"], 5).await?;
    for text in ["first request", "second request"] {
        wait_screen(&pty, text, 5).await?;
    }
    std::fs::write(&gate, "")?;
    pty.write(CTRL_C)?;
    wait_screen_clear(&pty, &["second request"], 5).await?;
    pty.write_str("third request\r")?;
    wait_screen(&pty, "echo(model-alpha): third request", 15).await?;
    wait_screen(&pty, "Type a message · ", 10).await?;
    assert_eq!(pty.screen_text().matches("echo(model-alpha)").count(), 1);
    close(pty).await?;
    let sessions = world.run(&["sessions"], 15).await;
    assert_eq!(sessions.stdout.lines().count(), 1, "{}", sessions.stdout);
    Ok(())
}

#[tokio::test]
async fn messages_typed_during_the_start_are_answered_together() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("open-the-session");
    let scenario = echo_scenario(&world).opens_once_file_exists(&gate);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("fix the parser\r")?;
    wait_screen(&pty, "Connecting", 5).await?;
    pty.write_str("and add a test\r")?;
    wait_screen(&pty, "2 queued", 5).await?;
    std::fs::write(&gate, "")?;
    wait_screen(&pty, "echo(model-alpha): fix the parser", 15).await?;
    wait_screen_clear(&pty, &["working"], 10).await?;
    let screen = pty.screen_text();
    assert_eq!(screen.matches("and add a test").count(), 2, "{screen}");
    assert_screen_absent(&pty, "cancelled");
    close(pty).await
}

#[tokio::test]
async fn a_harness_chosen_during_the_start_gets_the_message() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let slow = resume_scenario(&world).opens_once_file_exists(&world.path("never-written"));
    world.seed_fake_harness("slow", &slow);
    world.seed_fake_harness_as("quick", &echo_scenario(&world), false);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("fix the parser\r")?;
    wait_screen(&pty, "Connecting to slow", 5).await?;
    pty.write_str("/connect\r")?;
    wait_screen(&pty, "Configured (2)", 5).await?;
    focus_row_down(&pty, "quick", 4).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "echo(model-alpha): fix the parser", 10).await?;
    close(pty).await
}

#[tokio::test]
async fn leaving_a_screen_does_not_stop_the_start_behind_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let gate = world.path("open-the-session");
    let scenario = echo_scenario(&world).opens_once_file_exists(&gate);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("first request\r")?;
    wait_screen(&pty, "◌ first request", 10).await?;
    for (command, shown) in [
        ("/resume", "Sessions"),
        ("/tiers", "Lead"),
        ("/help", "Wheel"),
    ] {
        pty.write_str(&format!("{command}\r"))?;
        wait_screen(&pty, shown, 5).await?;
        pty.write(ESC)?;
        wait_screen_clear(&pty, &[shown], 5).await?;
        wait_screen(&pty, "Connecting to main", 5).await?;
    }
    std::fs::write(&gate, "")?;
    wait_screen(&pty, "echo(model-alpha): first request", 15).await?;
    close(pty).await
}

#[tokio::test]
async fn a_conversation_of_a_missing_folder_continues_in_the_open_one() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = resume_scenario(&world);
    scenario.capabilities.system_prompt = true;
    world.seed_fake_harness("main", &scenario);
    let missing = world.path("missing").display().to_string();
    seed_turn_history(&world.data_dir, &missing, 1, false, false).await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    resume_first(&pty, "question-0").await?;
    wait_screen(&pty, "Continues in", 10).await?;
    let screen = pty.screen_text().split_whitespace().collect::<String>();
    let folder = canonical_workspace(&world);
    let notice = format!("Continuesin{folder}fromthesavedhistory.Itwasin{missing}before");
    assert!(screen.contains(&notice), "{}", pty.screen_text());
    assert_screen(&pty, "answer-0");
    close(pty).await
}

#[tokio::test]
async fn messages_that_waited_when_acpc_ended_are_typed_in_again() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let workspace = canonical_workspace(&world);
    let queued =
        |text: &str| json!({"kind": "prompt_queued", "turn_id": Uuid::new_v4(), "text": text});
    let mut research = queued("why it fails");
    research["research"] = json!({"depth": "deep"});
    let events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": workspace}),
        json!({"kind": "prompt_submitted", "text": "the interrupted question", "turn_id": Uuid::new_v4()}),
        queued("then clean up"),
        research,
    ];
    let id = Uuid::new_v4().to_string();
    insert_seed(&world.data_dir, &id, &workspace, now_ms(), events).await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    resume_first(&pty, "the interrupted question").await?;
    wait_screen(&pty, "/deep-research --deep why it fails", 10).await?;
    assert_screen(&pty, "then clean up");
    pty.write(CTRL_C)?;
    wait_screen_clear(&pty, &["then clean up"], 5).await?;
    close(pty).await
}

fn working_scenario(world: &AcpcWorld) -> (Scenario, PathBuf) {
    let (mut scenario, resume_gate) = gated(world);
    scenario.capabilities.mid_turn_prompts = false;
    scenario.capabilities.mid_turn_steer = false;
    let answer = |steps| PromptScript {
        expect_text: None,
        ack: None,
        steps,
    };
    let working = vec![
        text("half an answer"),
        Step::WaitFile {
            path: world.path("finish-the-turn").display().to_string(),
            timeout_ms: Some(60_000),
        },
        text(" and the other half"),
        finish(),
    ];
    scenario.prompts = vec![
        answer(vec![text("the first answer"), finish()]),
        answer(working),
    ];
    (scenario, resume_gate)
}

async fn keep_it_busy(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, "Type a message", 10).await?;
    pty.write_str("first question\r")?;
    wait_screen(pty, "the first answer", 10).await?;
    pty.write_str("long work\r")?;
    wait_screen(pty, "half an answer", 10).await?;
    pty.write_str("a waiting message\r")?;
    wait_screen(pty, "1 queued", 5).await
}

fn draft_is_complete(pty: &PtySessionHandle) -> bool {
    let screen = pty.screen_text();
    let place = |text| screen.rfind(text);
    place("a waiting message").is_some() && place("a waiting message") < place("a draft")
}

#[tokio::test]
async fn a_session_that_works_is_left_on_the_second_enter() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (scenario, resume_gate) = working_scenario(&world);
    world.seed_fake_harness("main", &scenario);
    seed_turn_history(
        &world.data_dir,
        &canonical_workspace(&world),
        1,
        false,
        false,
    )
    .await?;
    let pty = spawn_tui(&world, &[])?;
    keep_it_busy(&pty).await?;
    resume_first(&pty, "question-0").await?;
    wait_screen(&pty, "Still working: long work · Enter again stops it", 5).await?;
    assert_screen_absent(&pty, "Opening the session");
    pty.write(ENTER)?;
    wait_screen(&pty, "Opening the session", 5).await?;
    assert_screen(&pty, "half an answer");
    type_into_composer(&pty, "a draft").await?;
    std::fs::write(&resume_gate, "")?;
    wait_screen(&pty, "answer-0", 10).await?;
    wait_screen(&pty, "stopped: long work", 5).await?;
    assert_screen_absent(&pty, "half an answer");
    assert!(draft_is_complete(&pty), "{}", pty.screen_text());
    close(pty).await
}

#[tokio::test]
async fn a_new_session_keeps_its_command_until_it_is_confirmed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (scenario, _) = working_scenario(&world);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    keep_it_busy(&pty).await?;
    pty.write_str("/new\r")?;
    wait_screen(&pty, "Enter again stops it", 5).await?;
    pty.write_str("s")?;
    wait_screen_clear(&pty, &["Enter again stops it"], 5).await?;
    pty.write_str("\u{7f}\r")?;
    wait_screen(&pty, "Enter again stops it", 5).await?;
    assert_screen(&pty, "half an answer");
    pty.write(ENTER)?;
    wait_screen(&pty, "stopped: long work", 10).await?;
    assert_screen_absent(&pty, "half an answer");
    assert_screen(&pty, "a waiting message");
    close(pty).await
}

#[tokio::test]
async fn a_copy_made_during_a_turn_ends_before_that_turn() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (scenario, _) = working_scenario(&world);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    keep_it_busy(&pty).await?;
    pty.write_str("/fork\r")?;
    wait_screen(&pty, "Enter again stops it", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "a copy of the previous one", 10).await?;
    assert_screen(&pty, "stopped: long work");
    assert_screen(&pty, "the first answer");
    assert_screen_absent(&pty, "half an answer");
    close(pty).await
}
