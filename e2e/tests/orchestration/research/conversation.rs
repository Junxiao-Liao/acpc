use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::FakeOptionSpec;
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::process::CliSession;

use super::channels::{channel, worker_command};
use acpc_e2e::orchestration_support::research::*;

const REPORT_LINE: &str = "It is 330 metres tall [1].";
const ADDED: &str = "Only count the tower itself";
const CONTINUE_WITH: &str = "<user_task>Count the antenna too</user_task>";
const PRIVATE_PAGE: &str = "http://10.1.2.3/tower";
const ALLOW_WEB: &str = "/allow-web-for-this-research";

fn answering(texts: &[&str]) -> Vec<PromptScript> {
    texts
        .iter()
        .map(|answer| script(vec![text(*answer), finish()]))
        .collect()
}

fn found_and_published() -> Vec<Step> {
    vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        publish("It is 330 metres tall [p1]."),
        finish(),
    ]
}

fn plain_session(world: &AcpcWorld, extra: &[&str]) -> anyhow::Result<CliSession> {
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "lead"])
        .args(extra);
    CliSession::spawn_command(command)
}

fn prompts(world: &AcpcWorld) -> Vec<String> {
    records(world, "lead")
        .into_iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["text"].as_str().map(str::to_owned))
        .collect()
}

fn position(prompts: &[String], text: &str) -> usize {
    let found: Vec<_> = prompts
        .iter()
        .enumerate()
        .filter(|(_, prompt)| prompt.contains(text))
        .map(|(index, _)| index)
        .collect();
    assert_eq!(found.len(), 1, "{text}: {prompts:#?}");
    found[0]
}

fn assert_carries_the_report(prompt: &str) {
    assert!(
        prompt.starts_with("The user ran a deep research in this conversation.")
            && prompt.contains("\n<report>\n# Height of the tower\n")
            && prompt.contains(REPORT_LINE)
            && prompt
                .trim_end()
                .ends_with("\n</report>\n\nwhat comes next"),
        "{prompt}"
    );
}

async fn finished_events(world: &AcpcWorld, session: CliSession) -> anyhow::Result<Vec<Value>> {
    let id = session.wait_session_id(5).await?.to_string();
    let outcome = session.wait_exit(15).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_logs_clean(&[role_paths(world, "lead").0]);
    Ok(world.replay_events(&id, None).await)
}

#[tokio::test]
async fn the_main_agent_reads_a_report_once_with_the_next_prompt() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(&mut agent, vec![script(found_and_published())]);
    agent.prompts = answering(&["next answer", "last answer"]);
    world.seed_fake_harness_as("lead", &agent, true);

    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line(COMMAND).await?;
    session.wait_stdout(REPORT_LINE, 1, 20).await?;
    session.wait_stderr("1 source", 1, 10).await?;
    let asked_before = prompts(&world);
    assert!(
        asked_before
            .iter()
            .all(|prompt| prompt.contains(QUESTION) || prompt.starts_with("Check these")),
        "{asked_before:#?}"
    );
    for (prompt, answer) in [
        ("what comes next", "next answer"),
        ("and after that", "last answer"),
    ] {
        session.send_line(prompt).await?;
        session.wait_stdout(answer, 1, 10).await?;
    }
    let events = finished_events(&world, session).await?;

    let asked = prompts(&world);
    assert_eq!(asked[position(&asked, "and after that")], "and after that");
    assert_carries_the_report(&asked[position(&asked, "what comes next")]);
    let shown: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "prompt_submitted")
        .map(|event| event["text"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(shown, [QUESTION, "what comes next", "and after that"]);
    Ok(())
}

#[tokio::test]
async fn a_command_of_the_harness_does_not_carry_the_report() {
    let world = AcpcWorld::new();
    let mut agent = attachable(&world);
    research_lead(&mut agent, vec![script(found_and_published())]);
    world.seed_fake_harness_as("lead", &agent, true);
    let researched = research(&world, &[]).await;
    assert!(researched.success(), "{}", researched.stderr);
    let id = researched.session_id().expect("session id");
    for prompt in ["/compact now", "what comes next"] {
        let answered = world
            .run_in(&["--resume", &id, "--prompt", prompt], &world.workspace, 20)
            .await;
        assert!(answered.success(), "{}", answered.stderr);
    }

    let asked = prompts(&world);
    assert_eq!(asked[position(&asked, "/compact now")], "/compact now");
    assert_carries_the_report(&asked[position(&asked, "what comes next")]);
}

#[tokio::test]
async fn text_typed_during_research_reaches_its_lead() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let (reached, typed) = (world.path("reached"), world.path("typed"));
    let mut first = vec![mark(&reached), wait_file(&typed)];
    first.extend([set_plan("open"), delegate(WORKER_QUESTION), finish()]);
    let (working, told) = (world.path("working"), world.path("told"));
    let woken = script(vec![
        Step::ExpectPromptContains {
            text: "Count the antenna too".into(),
        },
        mark(&told),
        finish(),
    ]);
    let written = script(vec![publish("It is 330 metres tall [p1]."), finish()]);
    research_lead(&mut agent, vec![script(first), woken, written]);
    let worker = script(vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        mark(&working),
        wait_file(&told),
        finish(),
    ]);
    researcher(&mut agent, WORKER_QUESTION, vec![worker]);
    world.seed_fake_harness_as("lead", &agent, true);

    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line(COMMAND).await?;
    wait_for_file(&reached, 20).await?;
    session.send_line(ADDED).await?;
    session.wait_stderr("Added to the research", 1, 10).await?;
    std::fs::write(&typed, "typed")?;
    wait_for_file(&working, 20).await?;
    session.send_line("Count the antenna too").await?;
    session.wait_stdout(REPORT_LINE, 1, 20).await?;
    let events = finished_events(&world, session).await?;

    let plan = answers(&records(&world, "lead"), "plan");
    let answer = plan[0].to_string();
    assert!(
        answer.contains("The user adds to this research:") && answer.contains(ADDED),
        "{answer}"
    );
    let steered: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "prompt_submitted" && event["steered"] == true)
        .map(|event| event["text"].as_str().unwrap_or_default())
        .collect();
    assert_eq!(steered, [ADDED, "Count the antenna too"]);
    Ok(())
}

#[tokio::test]
async fn text_typed_while_the_report_is_answered_does_not_replace_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = channel(&world, false, false);
    let (reached, typed) = (world.path("reached"), world.path("typed"));
    let written = script(vec![
        page_opened("open", PAGE, FACT),
        worker_command(&["save-passage", &passage(PAGE, FACT).to_string()], "saved"),
        mark(&reached),
        wait_file(&typed),
        text("# Height of the tower\n\nIt is 330 metres tall [p1]."),
        finish(),
    ]);
    let nothing_new = script(vec![
        Step::ExpectPromptContains { text: ADDED.into() },
        text("It already counts only the tower."),
        finish(),
    ]);
    research_lead(&mut agent, vec![written, nothing_new]);
    world.seed_fake_harness_as("lead", &agent, true);

    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line(COMMAND).await?;
    wait_for_file(&reached, 20).await?;
    session.send_line(ADDED).await?;
    session.wait_stderr("Added to the research", 1, 10).await?;
    std::fs::write(&typed, "typed")?;
    session.wait_stdout(REPORT_LINE, 1, 20).await?;
    finished_events(&world, session).await?;
    Ok(())
}

#[tokio::test]
async fn research_waits_behind_a_running_turn_and_keeps_later_prompts_waiting() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let (reached, queued) = (world.path("reached"), world.path("queued"));
    let mut main_agent = answering(&["first answer", "last answer"]);
    main_agent[0]
        .steps
        .splice(0..0, [mark(&reached), wait_file(&queued)]);
    agent
        .prompts_by_task
        .insert("first prompt".into(), main_agent);
    research_lead(&mut agent, vec![script(found_and_published())]);
    world.seed_fake_harness_as("lead", &agent, true);

    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line("first prompt").await?;
    wait_for_file(&reached, 10).await?;
    session.send_line(COMMAND).await?;
    session.send_line("last prompt").await?;
    session.wait_stderr("Prompt queued", 3, 10).await?;
    std::fs::write(&queued, "queued")?;
    session.wait_stdout("last answer", 1, 30).await?;
    let stderr = session.stderr_so_far();
    assert!(!stderr.contains("Added to the research"), "{stderr}");
    finished_events(&world, session).await?;

    let asked = prompts(&world);
    let first = position(&asked, "first prompt");
    let research = position(&asked, QUESTION);
    let last = position(&asked, "last prompt");
    assert!(first < research && research < last, "{asked:#?}");
    assert!(asked[last].contains(REPORT_LINE), "{asked:#?}");
    Ok(())
}

#[tokio::test]
async fn a_stopped_research_goes_on_with_its_plan_and_passages() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = attachable(&world);
    let reached = world.path("reached");
    let first = script(vec![
        set_plan("open"),
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        mark(&reached),
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ]);
    research_lead(&mut agent, vec![first]);
    let expected = [QUESTION, "How is it measured?", FACT]
        .map(|text| Step::ExpectPromptContains { text: text.into() });
    let mut second = script(expected.into());
    second
        .steps
        .extend([publish("It is 330 metres tall [p1]."), finish()]);
    agent
        .prompts_by_task
        .insert("Count the antenna too".into(), vec![second]);
    checker(&mut agent, "1 yes");
    world.seed_fake_harness_as("lead", &agent, true);

    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line("/deep-research --continue").await?;
    session
        .wait_stderr("There is no earlier research in this conversation.", 1, 10)
        .await?;
    session.send_line(COMMAND).await?;
    wait_for_file(&reached, 20).await?;
    session.send_line("/cancel").await?;
    session.wait_stderr("Research stopped", 1, 10).await?;
    let id = session.wait_session_id(5).await?.to_string();
    let outcome = session.wait_exit(10).await?;
    assert!(outcome.success(), "{}", outcome.stderr);

    let continued = world
        .run_in(
            &[
                "--resume",
                &id,
                "--prompt",
                &format!("/deep-research --continue {CONTINUE_WITH}"),
            ],
            &world.workspace,
            30,
        )
        .await;

    assert!(continued.success(), "{}", continued.stderr);
    assert!(
        continued.stdout.contains(REPORT_LINE),
        "{}",
        continued.stdout
    );
    assert_logs_clean(&[role_paths(&world, "lead").0]);
    let events = world.replay_events(&id, None).await;
    let runs: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "prompt_submitted")
        .collect();
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[1]["research"]["continues"], runs[0]["turn_id"]);
    assert_eq!(runs[1]["text"], CONTINUE_WITH);
    assert_eq!(citations(&events)[0]["passage"], "p1");
    Ok(())
}

#[tokio::test]
async fn a_continued_research_can_save_as_many_passages_as_the_first() {
    let world = AcpcWorld::new();
    let mut agent = attachable(&world);
    let facts = |numbers: std::ops::RangeInclusive<usize>| {
        numbers.map(|number| save(PAGE, &format!("Fact number {number}.")))
    };
    let mut first = vec![page_opened("open", PAGE, "Fact number 1.")];
    first.extend(facts(1..=60));
    first.extend([publish("There are many facts [p60]."), finish()]);
    let mut second = vec![page_opened("open", PAGE, "Fact number 61.")];
    second.extend(facts(61..=61));
    second.extend([publish("There is one more fact [p61]."), finish()]);
    research_lead(&mut agent, vec![script(first)]);
    agent
        .prompts_by_task
        .insert("Count the antenna too".into(), vec![script(second)]);
    checker(&mut agent, "1 yes");
    world.seed_fake_harness_as("lead", &agent, true);
    let researched = research(&world, &[]).await;
    assert!(researched.success(), "{}", researched.stderr);
    let id = researched.session_id().expect("session id");

    let command = format!("/deep-research --continue {CONTINUE_WITH}");
    let continued = world
        .run_in(
            &["--resume", &id, "--prompt", &command],
            &world.workspace,
            30,
        )
        .await;

    assert!(continued.success(), "{}", continued.stderr);
    assert!(
        continued.stdout.contains("There is one more fact [1]."),
        "{}",
        continued.stdout
    );
    let saved = answers(&records(&world, "lead"), "saved");
    let last = saved.last().expect("saved passage");
    assert_eq!(
        last,
        &json!({"id":"p61","origin":"tool_output","saved":61,"limit":120})
    );
}

#[tokio::test]
async fn one_answer_lets_a_run_read_the_public_web() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let asks = |id: &str, url: &str, allowed: bool| {
        Step::Permission(PermissionStep {
            id: id.into(),
            tool_call: Some(json!({
                "toolCallId":id,
                "title":format!("Fetch {url}"),
                "kind":"fetch",
                "rawInput":{"url":url},
            })),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some(if allowed { "once" } else { "deny" }.into()),
            ..PermissionStep::default()
        })
    };
    let first = script(vec![
        asks("lead-page", PAGE, true),
        asks("lead-other-page", "https://example.org/height", true),
        delegate(WORKER_QUESTION),
        finish(),
    ]);
    let written = script(vec![publish("It is 330 metres tall [p1]."), finish()]);
    let again = script(vec![
        asks("second-run", PAGE, true),
        publish("It is still 330 metres tall [p1]."),
        finish(),
    ]);
    research_lead(&mut agent, vec![first, written]);
    agent
        .prompts_by_task
        .insert("Count the antenna too".into(), vec![again]);
    let mut worker = finding_researcher();
    worker[0].steps.splice(
        0..0,
        [
            asks("worker-page", PAGE, true),
            asks("worker-private", PRIVATE_PAGE, false),
        ],
    );
    researcher(&mut agent, WORKER_QUESTION, worker);
    world.seed_fake_harness_as("lead", &agent, true);

    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line(COMMAND).await?;
    session.wait_stderr(ALLOW_WEB, 1, 20).await?;
    session.send_line(ALLOW_WEB).await?;
    session
        .wait_stderr(&format!("Fetch {PRIVATE_PAGE}"), 1, 20)
        .await?;
    session.wait_stderr("/deny", 2, 10).await?;
    let shown = session.stderr_so_far();
    assert_eq!(shown.matches(ALLOW_WEB).count(), 1, "{shown}");
    session.send_line("/deny").await?;
    session.wait_stdout(REPORT_LINE, 1, 20).await?;
    session
        .send_line(&format!("/deep-research --continue {CONTINUE_WITH}"))
        .await?;
    session.wait_stderr(ALLOW_WEB, 2, 20).await?;
    session.send_line("/approve").await?;
    session.wait_stdout("still 330 metres", 1, 20).await?;
    let events = finished_events(&world, session).await?;

    let not_offered: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "permission_requested")
        .map(|event| &event["card"])
        .filter(|card| card["web_for_research"] != true)
        .collect();
    assert_eq!(not_offered.len(), 1, "{not_offered:?}");
    assert_eq!(not_offered[0]["title"], format!("Fetch {PRIVATE_PAGE}"));
    Ok(())
}

#[tokio::test]
async fn an_agent_that_checks_citations_opens_in_manual() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut agent, _, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V2, true, true, false);
    agent.record_config_options = true;
    agent.controls.modes = ["default", "bypassPermissions"]
        .map(|mode| FakeOptionSpec {
            value: mode.into(),
            name: mode.into(),
            description: None,
            group: None,
        })
        .into();
    agent.controls.current_mode = "default".into();
    research_lead(&mut agent, vec![script(found_and_published())]);
    agent.prompts = answering(&["1 yes"]);
    world.seed_fake_harness_as("lead", &agent, true);
    let store = db::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    settings.approval_mode = "bypass".into();
    store.save_settings(&settings).await?;
    drop(store);

    let mut session = plain_session(&world, &[])?;
    session.wait_stderr("Session: ", 1, 10).await?;
    session.send_line(COMMAND).await?;
    session.wait_stdout(REPORT_LINE, 1, 20).await?;
    finished_events(&world, session).await?;

    let rows = records(&world, "lead");
    let mode_before = |start: &str| {
        let prompt = rows
            .iter()
            .position(|row| {
                row["kind"] == "prompt"
                    && row["text"]
                        .as_str()
                        .is_some_and(|text| text.contains(start))
            })
            .expect(start);
        rows[..prompt]
            .iter()
            .rfind(|row| row["kind"] == "set_config" && row["config"] == "mode")
            .map(|row| row["value"].clone())
    };
    assert_eq!(mode_before(QUESTION), Some(json!("bypassPermissions")));
    assert_eq!(
        mode_before("Check these statements."),
        Some(json!("default"))
    );
    Ok(())
}
