use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeModelSpec, FakeOptionSpec, FakeVersion, PermissionStep, PromptScript,
    RpcErrorSpec, Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::read_jsonl;
use acpc_e2e::process::{CliSession, wait_for_pid_exit};
use acpc_e2e::pty::PtySession;
use acpc_e2e::tui_support::{CTRL_C, END_OF_INPUT};
use acpc_protocol::orchestration::Tier;
use serde_json::json;

fn options(values: &[&str]) -> Vec<FakeOptionSpec> {
    values
        .iter()
        .map(|value| FakeOptionSpec {
            value: (*value).into(),
            name: (*value).into(),
            description: None,
            group: None,
        })
        .collect()
}

fn answer_script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

fn recorded_scenario(world: &AcpcWorld, id: &str) -> Scenario {
    let mut scenario = standard_scenario(world, FakeVersion::V2);
    scenario.session_id = format!("{id}-native");
    scenario.records_file = Some(world.path(&format!("{id}.jsonl")).display().to_string());
    scenario.record_config_options = true;
    scenario.prompt_at_most_once = false;
    scenario.repeat_last_prompt = true;
    scenario.prompts = vec![answer_script(vec![text("fixture answer"), finish()])];
    scenario
}

fn quiet_attach() -> AttachScript {
    AttachScript {
        steps: vec![
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            finish(),
        ],
        ..AttachScript::default()
    }
}

fn selected_values(world: &AcpcWorld, id: &str, option: &str) -> Vec<String> {
    read_jsonl(&world.path(&format!("{id}.jsonl")))
        .iter()
        .filter(|row| row["kind"] == "set_config" && row["config"] == option)
        .filter_map(|row| row["value"].as_str().map(str::to_owned))
        .collect()
}

fn plain_session(world: &AcpcWorld, extra: &[&str]) -> anyhow::Result<CliSession> {
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .arg("--plain")
        .args(extra);
    CliSession::spawn_command(command)
}

#[tokio::test]
async fn saved_lead_model_applies_only_to_the_lead_harness() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for (id, model) in [("alpha", "alpha-model"), ("beta", "beta-model")] {
        let mut scenario = recorded_scenario(&world, id);
        scenario.controls.models = [model, "shared-model"]
            .into_iter()
            .map(|id| FakeModelSpec {
                id: id.into(),
                name: id.into(),
                description: None,
            })
            .collect();
        scenario.controls.current_model = "shared-model".into();
        scenario.attach = Some(quiet_attach());
        world.seed_fake_harness_as(id, &scenario, id == "alpha");
    }
    let saved = world
        .run(
            &[
                "fusion",
                "set",
                "--mode",
                "1",
                "--lead",
                "alpha",
                "--lead-model",
                "alpha-model",
            ],
            15,
        )
        .await;
    assert!(saved.success(), "fusion set failed: {}", saved.stderr);

    let beta = world.prompt("beta", "answer").await;
    assert!(
        beta.success(),
        "beta launch failed: {}\n{}",
        beta.stderr,
        world.fixture_diagnostics()
    );
    let session = beta.session_id().expect("beta session id");
    let resumed = world
        .run_in(
            &["--resume", &session, "--prompt", "answer again"],
            &world.workspace,
            15,
        )
        .await;
    assert!(resumed.success(), "beta resume failed: {}", resumed.stderr);
    assert_eq!(
        selected_values(&world, "beta", "model"),
        Vec::<String>::new(),
        "the lead harness model was sent to another harness"
    );
    let bound = world.replay_events(&session, None).await;
    assert!(
        bound
            .iter()
            .filter(|event| event["kind"] == "harness_bound")
            .all(|event| event["model_id"] == "shared-model"),
        "{bound:?}"
    );

    let alpha = world.prompt("alpha", "answer").await;
    assert!(alpha.success(), "alpha launch failed: {}", alpha.stderr);
    assert_eq!(selected_values(&world, "alpha", "model"), ["alpha-model"]);
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn plain_switch_keeps_the_saved_approval_mode() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for (id, default) in [("source", true), ("target", false)] {
        let mut scenario = recorded_scenario(&world, id);
        let edit = answer_script(vec![
            Step::Permission(PermissionStep {
                id: "permission".into(),
                title: "Update notes".into(),
                command: Some("update-notes write".into()),
                expect_outcome: Some("selected".into()),
                expect_option_id: Some("once".into()),
                ..PermissionStep::default()
            }),
            text(format!("{id} finished")),
            finish(),
        ]);
        let handoff = (!default).then(|| answer_script(vec![finish()]));
        scenario.prompts = handoff.into_iter().chain([edit]).collect();
        scenario.controls.modes = options(&["build", "plan"]);
        scenario.controls.current_mode = "build".into();
        world.seed_fake_harness_as(id, &scenario, default);
    }
    let store = db::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "bypass".into();
    store.save_settings(&settings).await?;
    drop(store);

    let mut session = plain_session(&world, &["--harness", "source"])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line("first").await?;
    session.wait_stdout("source finished", 1, 10).await?;
    session.send_line("/switch target").await?;
    session.wait_stderr("Harness: target", 1, 10).await?;
    session.send_line("second").await?;
    session.wait_stdout("target finished", 1, 10).await?;
    let outcome = session.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert!(
        !outcome.stderr.contains("/approve"),
        "a bypassed request was shown for approval: {}",
        outcome.stderr
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn plain_effort_steps_from_an_unknown_level_to_the_first() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = recorded_scenario(&world, "fixture");
    scenario.controls.effort_options = options(&["low", "medium", "high"]);
    scenario.controls.current_effort = "unreported".into();
    world.seed_fake_harness("fixture", &scenario);
    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    for (count, level) in ["low", "medium", "high", "high"].into_iter().enumerate() {
        session.send_line("/effort").await?;
        session.wait_stderr("Effort: ", count + 1, 10).await?;
        assert!(
            session
                .stderr_so_far()
                .trim_end()
                .ends_with(&format!("Effort: {level}")),
            "{}",
            session.stderr_so_far()
        );
    }
    let outcome = session.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_eq!(
        selected_values(&world, "fixture", "effort"),
        ["low", "medium", "high", "high"]
    );
    world.assert_clean_fixture();
    Ok(())
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn plain_answers_begin_on_their_own_line() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("alpha", &recorded_scenario(&world, "alpha"));
    let mut session = plain_session(&world, &["--harness", "alpha"])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    for count in 1..=2 {
        session.send_line("hello").await?;
        session.wait_stdout("fixture answer", count, 10).await?;
    }
    let outcome = session.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_eq!(outcome.stdout, "fixture answer\nfixture answer");
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn an_interrupt_ends_a_plain_login_and_the_session_goes_on() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let login = world
        .seed_waiting_login("main", &recorded_scenario(&world, "main"))
        .await;
    let session = PtySession::spawn(
        &acpc_e2e::resolve_acpc_bin().display().to_string(),
        &[
            "--plain".to_owned(),
            "--data-dir".to_owned(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
    )?;
    session.write_str("/login\r")?;
    session.wait_for_text("ABCD-1234", 10).await?;
    let process = login.take_process_id().await?;
    session.write(CTRL_C)?;
    session.wait_for_text("Login cancelled", 10).await?;
    assert!(wait_for_pid_exit(process, 5).await);
    session.write_str("after the login\r")?;
    session.wait_for_text("fixture answer", 10).await?;
    session.write(END_OF_INPUT)?;
    assert!(session.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn one_shot_run_fails_when_the_answer_cannot_be_written() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("fixture", &recorded_scenario(&world, "fixture"));
    let (output, _kept_open) = acpc_e2e::unwritable_output::unwritable_output()?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--prompt", "answer"])
        .stdin(std::process::Stdio::null())
        .stdout(output)
        .stderr(std::process::Stdio::piped());
    let outcome = acpc_e2e::acpc_world::run_capture(&mut command, 15).await;
    assert!(
        !outcome.success() && outcome.stderr.contains("\nError: "),
        "a lost answer was reported as success: {}",
        outcome.stderr
    );
    Ok(())
}

fn prompts_sent(world: &AcpcWorld, id: &str) -> Vec<String> {
    read_jsonl(&world.path(&format!("{id}.jsonl")))
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn a_plain_session_goes_on_after_failed_turns() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut refusing = recorded_scenario(&world, "refusing");
    refusing.prompt_error = Some(RpcErrorSpec {
        code: -32000,
        message: "rate limit reached".into(),
        data: None,
    });
    world.seed_fake_harness_as("refusing", &refusing, false);
    let mut crashing = recorded_scenario(&world, "crashing");
    crashing.attach = Some(quiet_attach());
    crashing.prompts_by_task = [(
        "first".to_owned(),
        vec![answer_script(vec![Step::Exit { code: 7 }])],
    )]
    .into();
    world.seed_fake_harness_as("crashing", &crashing, false);

    let mut session = plain_session(&world, &["--harness", "refusing"])?;
    session.send_line("first\nsecond").await?;
    session.wait_stderr("rate limit reached", 2, 10).await?;
    let outcome = session.wait_exit(10).await?;
    assert!(!outcome.success(), "{}", outcome.stderr);

    let mut session = plain_session(&world, &["--harness", "crashing"])?;
    session.send_line("first\nsecond").await?;
    session.wait_stdout("fixture answer", 1, 10).await?;
    assert_eq!(session.stderr_so_far().matches("Error: ").count(), 1);
    let outcome = session.wait_exit(10).await?;
    assert!(!outcome.success(), "{}", outcome.stderr);
    Ok(())
}

#[tokio::test]
async fn commands_typed_during_a_plain_turn_are_not_lost() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut source = recorded_scenario(&world, "source");
    source.prompts = vec![answer_script(vec![
        Step::Permission(PermissionStep {
            id: "permission".into(),
            title: "Update notes".into(),
            command: Some("update-notes write".into()),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some("once".into()),
            ..PermissionStep::default()
        }),
        text("source finished"),
        finish(),
    ])];
    world.seed_fake_harness_as("source", &source, true);
    let mut target = recorded_scenario(&world, "target");
    target.record_prompts = true;
    target.controls.models = ["target-model", "other-model"]
        .map(|id| FakeModelSpec {
            id: id.into(),
            name: id.into(),
            description: None,
        })
        .into();
    target.controls.current_model = "target-model".into();
    world.seed_fake_harness_as("target", &target, false);

    let mut session = plain_session(&world, &["--harness", "source"])?;
    session.send_line("first").await?;
    session.wait_stderr("/approve", 1, 10).await?;
    let typed = "/switch missing\n/switch target\n/model other-model\nsecond\n/export during.md";
    session.send_line(typed).await?;
    session.wait_stderr("during.md", 1, 10).await?;
    session.send_line("/approve").await?;
    session.wait_stdout("source finished", 1, 10).await?;
    session.wait_stdout("fixture answer", 1, 10).await?;
    let outcome = session.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert!(
        !outcome.stderr.contains("Unknown harness"),
        "{}",
        outcome.stderr
    );
    assert_eq!(selected_values(&world, "target", "model"), ["other-model"]);
    let sent = prompts_sent(&world, "target");
    assert!(
        sent.last().is_some_and(|text| text.contains("second")),
        "{sent:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn plain_mode_sends_the_commands_of_the_harness_and_paths() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = recorded_scenario(&world, "main");
    scenario.record_prompts = true;
    scenario.controls.available_commands =
        vec![json!({"name": "compact", "description": "Compact the context"})];
    world.seed_fake_harness("main", &scenario);
    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    for (count, line) in ["/compact now", "/etc/hosts has a wrong line"]
        .into_iter()
        .enumerate()
    {
        session.send_line(line).await?;
        session.wait_stdout("fixture answer", count + 1, 10).await?;
    }
    session.send_line("/modle other").await?;
    session.wait_stderr("Commands: ", 1, 10).await?;
    let outcome = session.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_eq!(
        prompts_sent(&world, "main"),
        ["/compact now", "/etc/hosts has a wrong line"]
    );
    Ok(())
}

#[tokio::test]
async fn plain_model_takes_an_id_that_the_harness_does_not_list() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = recorded_scenario(&world, "main");
    scenario.controls.takes_unlisted_models = true;
    world.seed_fake_harness("main", &scenario);
    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line("/model brand-new-model").await?;
    session.wait_stderr("Model: brand-new-model", 1, 10).await?;
    let outcome = session.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_eq!(
        selected_values(&world, "main", "model"),
        ["brand-new-model"]
    );
    Ok(())
}

#[tokio::test]
async fn a_long_turn_is_printed_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let message = |kind: &str, id: &str, text: &str| Step::Update {
        update: json!({
            "sessionUpdate": kind,
            "messageId": id,
            "content": [{"type": "text", "text": text}],
        }),
    };
    let long = "every word counts ".repeat(6_000);
    let long_id = "long".repeat(100);
    let mut steps = Vec::new();
    for index in 0..100 {
        let (id, text) = (format!("message-{index}"), format!("answer {index}"));
        steps.push(message("agent_message_chunk", &id, &text));
        steps.push(message("agent_message", &id, &text));
    }
    let (start, _) = long.split_at(70_000);
    steps.push(message("agent_message_chunk", &long_id, start));
    steps.push(message("agent_message", &long_id, &long));
    steps.push(finish());
    let mut scenario = recorded_scenario(&world, "main");
    scenario.prompts = vec![answer_script(steps)];
    world.seed_fake_harness("main", &scenario);
    let completed = world.prompt("main", "hello").await;
    assert!(completed.success(), "{}", completed.stderr);
    let answers: String = (0..100).map(|index| format!("answer {index}\n")).collect();
    assert_eq!(completed.stdout, format!("{answers}{long}"));
    Ok(())
}

#[tokio::test]
async fn every_lead_harness_keeps_its_own_model() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for id in ["alpha", "beta"] {
        world.seed_fake_harness_as(id, &recorded_scenario(&world, id), id == "alpha");
    }
    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    let lead = async |arguments: &[&str]| {
        let saved = world.run(arguments, 15).await;
        assert!(saved.success(), "{arguments:?} failed: {}", saved.stderr);
        let settings = store.load_settings().await.expect("settings");
        (
            settings.lead_harness.unwrap_or_default(),
            settings.lead_model.unwrap_or_default(),
        )
    };
    let set = async |change: &[&str]| lead(&[&["fusion", "set"], change].concat()).await;
    let expected = |harness: &str, model: &str| (harness.to_owned(), model.to_owned());

    assert_eq!(
        set(&["--lead-model", "alpha-model"]).await,
        expected("alpha", "alpha-model")
    );
    assert_eq!(set(&["--lead", "beta"]).await, expected("beta", ""));
    assert_eq!(
        set(&["--lead-model", "beta-model"]).await,
        expected("beta", "beta-model")
    );
    assert_eq!(
        set(&["--lead", "alpha"]).await,
        expected("alpha", "alpha-model")
    );
    assert_eq!(
        set(&["--lead", "alpha", "--mode", "1"]).await,
        expected("alpha", "alpha-model")
    );
    let harness = acpc_e2e::resolve_fake_acp_bin().display().to_string();
    assert_eq!(
        lead(&["harness", "add", "beta", &harness, "--default"]).await,
        expected("beta", "beta-model")
    );
    store
        .set_tier_preferences(Tier::Lead, "alpha", Some("alpha-other"), None, None)
        .await?;
    assert_eq!(
        store.load_settings().await?.lead_model.as_deref(),
        Some("beta-model"),
        "a model chosen for another harness became the lead model"
    );
    Ok(())
}

#[tokio::test]
async fn one_shot_run_fails_when_its_answer_cannot_be_saved() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V1);
    scenario.prompts = vec![answer_script(vec![text("the answer"), finish()])];
    world.seed_fake_harness("main", &scenario);
    db::connect(&world.data_dir)
        .await?
        .execute(
            "CREATE TRIGGER refuse_updates BEFORE INSERT ON session_events \
             WHEN NEW.kind = 'agent_update' BEGIN SELECT RAISE(ABORT, 'the disk is full'); END",
            (),
        )
        .await?;
    let completed = world.prompt("main", "hello").await;
    assert!(!completed.success(), "{completed:?}");
    assert!(
        completed.stderr.contains("the disk is full"),
        "{}",
        completed.stderr
    );
    Ok(())
}
