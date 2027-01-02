use super::conversation_commands::session_lineage;
use super::support::*;
use acpc_core::local_events::branch::{BranchPoint, NewBranch};
use acpc_e2e::acpc_world::split_earlier_conversation;
use acpc_e2e::fake_acp_spec::{FakeVersion, RpcErrorSpec};
use acpc_e2e::orchestration_support::read_jsonl;
use acpc_e2e::waiting::{LONGEST_WAIT, wait_until};
use acpc_protocol::events::Event;
use anyhow::Context;
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;
use uuid::Uuid;

const NEXT_MESSAGE_CONTINUES: &str = "Your next message continues from here · files unchanged";

fn recorded_echo(world: &AcpcWorld) -> Scenario {
    let mut scenario = generic_echo_scenario(world);
    scenario.prompts = vec![PromptScript {
        steps: vec![text("answered"), finish()],
        ..echo_prompt_script()
    }];
    scenario.record_prompts = true;
    scenario.record_session_params = true;
    scenario.records_file = Some(world.path("records.jsonl").display().to_string());
    scenario
}

fn records_of_kind(world: &AcpcWorld, kind: &str) -> Vec<serde_json::Value> {
    read_jsonl(&world.path("records.jsonl"))
        .into_iter()
        .filter(|row| row["kind"] == kind)
        .collect()
}

fn sent_texts(world: &AcpcWorld) -> Vec<String> {
    records_of_kind(world, "prompt")
        .iter()
        .filter_map(|row| row["text"].as_str().map(str::to_owned))
        .collect()
}

async fn wait_for_sent_texts(world: &AcpcWorld, count: usize) -> anyhow::Result<Vec<String>> {
    wait_until(&format!("{count} sent prompts"), async || {
        let texts = sent_texts(world);
        anyhow::ensure!(texts.len() >= count, "{texts:?}");
        Ok(texts)
    })
    .await
}

async fn wait_for_answers(
    pty: &PtySessionHandle,
    answer: &str,
    count: usize,
) -> anyhow::Result<()> {
    let awaited = format!("{count} times the answer {answer:?} and the end of the turn");
    wait_until_screen(pty, &awaited, |screen| {
        screen.matches(answer).count() == count && screen.contains(COMPOSER)
    })
    .await?;
    Ok(())
}

async fn talk_twice(world: &AcpcWorld) -> anyhow::Result<PtySessionHandle> {
    talk_twice_with_answers(world, "answered").await
}

async fn talk_twice_with_answers(
    world: &AcpcWorld,
    answer: &str,
) -> anyhow::Result<PtySessionHandle> {
    let pty = spawn_tui(world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    for (count, turn) in ["turn one", "turn two"].into_iter().enumerate() {
        type_line(&pty, turn).await?;
        wait_for_answers(&pty, answer, count + 1).await?;
    }
    Ok(pty)
}

async fn go_back_to_the_first_turn(pty: &PtySessionHandle) -> anyhow::Result<()> {
    go_back_to_an_answer_of_the_first_turn(pty, 1).await
}

async fn go_back_to_an_answer_of_the_first_turn(
    pty: &PtySessionHandle,
    answer: usize,
) -> anyhow::Result<()> {
    type_line(pty, "/tree").await?;
    wait_screen(pty, "acpc › Tree", 5).await?;
    wait_screen(pty, "here · ", 5).await?;
    pty.write(HOME)?;
    wait_for_marked_row(pty, "user   turn one").await?;
    for _ in 0..answer {
        press_and_wait_for_marked_row(pty, DOWN).await?;
    }
    pty.write(ENTER)?;
    wait_screen(pty, NEXT_MESSAGE_CONTINUES, 5).await?;
    wait_screen_clear(pty, &["acpc › Tree", "turn two"], 5).await?;
    wait_screen(pty, "turn one", 5).await
}

#[tokio::test]
async fn going_back_starts_nothing_until_a_message_is_sent() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &recorded_echo(&world));
    let pty = talk_twice(&world).await?;
    go_back_to_the_first_turn(&pty).await?;
    type_into_composer(&pty, "/com").await?;
    assert_screen_absent(&pty, "Connecting");
    pty.write(ESC)?;
    clear_composer(&pty, "/com").await?;
    assert_eq!(sent_texts(&world), ["turn one", "turn two"]);
    assert_eq!(records_of_kind(&world, "session_new").len(), 1);
    assert_eq!(session_lineage(&world.data_dir).await?.len(), 1);

    type_line(&pty, "another way").await?;
    wait_for_answers(&pty, "answered", 2).await?;
    let texts = wait_for_sent_texts(&world, 3).await?;
    assert_eq!(records_of_kind(&world, "session_new").len(), 2);
    let (earlier, message) = split_earlier_conversation(&texts[2]);
    assert!(
        earlier.contains("turn one") && earlier.contains("answered"),
        "{earlier}"
    );
    assert!(!earlier.contains("turn two"), "{earlier}");
    assert_eq!(message, "another way");
    assert_screen(&pty, "another way");
    assert_screen_absent(&pty, "earlier_conversation");
    let lineage = session_lineage(&world.data_dir).await?;
    assert_eq!(lineage.len(), 2, "{lineage:?}");
    assert_eq!(
        lineage[1].parent_session_id.as_deref(),
        Some(lineage[0].logical_session_id.as_str())
    );

    type_line(&pty, "further on").await?;
    assert_eq!(wait_for_sent_texts(&world, 4).await?[3], "further on");
    exit_success(pty, "going back TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn separate_answers_stay_separate_in_the_earlier_conversation() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = recorded_echo(&world);
    let answer = |message_id: &str, pieces: [&str; 2]| Step::Chunks {
        pieces: pieces.map(str::to_owned).to_vec(),
        message_id: Some(message_id.to_owned()),
    };
    scenario.prompts[0].steps = vec![
        answer("first", ["I ask ", "two workers."]),
        answer("second", ["The parser ", "is checked."]),
        finish(),
    ];
    world.seed_fake_harness("main", &scenario);
    let pty = talk_twice_with_answers(&world, "The parser is checked.").await?;
    go_back_to_an_answer_of_the_first_turn(&pty, 2).await?;
    type_line(&pty, "another way").await?;
    let texts = wait_for_sent_texts(&world, 3).await?;
    let (earlier, _) = split_earlier_conversation(&texts[2]);
    assert!(
        earlier.contains("I ask two workers.\n\nThe parser is checked."),
        "{earlier}"
    );
    exit_success(pty, "separate answers TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn going_back_and_quitting_leaves_no_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &recorded_echo(&world));
    let pty = talk_twice(&world).await?;
    go_back_to_the_first_turn(&pty).await?;
    type_line(&pty, "/export before.md").await?;
    wait_screen(&pty, "Exported to before.md", 5).await?;
    let exported = std::fs::read_to_string(world.workspace.join("before.md"))?;
    assert!(exported.contains("turn one"), "{exported}");
    assert!(!exported.contains("turn two"), "{exported}");
    exit_success(pty, "going back and quitting TUI").await?;
    assert_eq!(session_lineage(&world.data_dir).await?.len(), 1);
    assert_eq!(sent_texts(&world).len(), 2);
    Ok(())
}

#[tokio::test]
async fn the_screen_stays_usable_while_the_harness_of_a_branch_starts() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = recorded_echo(&world);
    world.seed_fake_harness("main", &scenario);
    let pty = talk_twice(&world).await?;
    let gate = TcpListener::bind(("127.0.0.1", 0)).await?;
    scenario.session_new_gate = Some(gate.local_addr()?);
    world.write_harness_scenario("main", &scenario);
    go_back_to_the_first_turn(&pty).await?;
    type_line(&pty, "another way").await?;
    let (mut release, _) = tokio::time::timeout(LONGEST_WAIT, gate.accept()).await??;
    wait_screen(&pty, "another way", 5).await?;
    pty.write_str("typed meanwhile")?;
    wait_screen(&pty, "typed meanwhile", 3).await?;
    assert_eq!(sent_texts(&world).len(), 2);
    release.write_u8(1).await?;
    let texts = wait_for_sent_texts(&world, 3).await?;
    assert_eq!(split_earlier_conversation(&texts[2]).1, "another way");
    wait_screen(&pty, "typed meanwhile", 5).await?;
    clear_composer(&pty, "typed meanwhile").await?;
    exit_success(pty, "slow branch TUI").await?;
    Ok(())
}

#[tokio::test]
async fn context_is_sent_again_after_a_refused_message_and_never_with_a_command()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = recorded_echo(&world);
    scenario.controls.available_commands =
        vec![json!({"name": "compact", "description": "Shorten the conversation"})];
    world.seed_fake_harness("main", &scenario);
    let pty = talk_twice(&world).await?;
    let answered = || PromptScript {
        steps: vec![text("answered"), finish()],
        ..echo_prompt_script()
    };
    scenario.prompts = vec![
        answered(),
        PromptScript {
            steps: vec![Step::Refuse(RpcErrorSpec {
                code: -32000,
                message: "too many requests".into(),
                data: None,
            })],
            ..echo_prompt_script()
        },
        answered(),
    ];
    world.write_harness_scenario("main", &scenario);
    go_back_to_the_first_turn(&pty).await?;
    type_line(&pty, "/compact").await?;
    assert_eq!(wait_for_sent_texts(&world, 3).await?[2], "/compact");
    wait_for_answers(&pty, "answered", 2).await?;
    type_line(&pty, "refused message").await?;
    wait_screen(&pty, "too many requests", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;
    type_line(&pty, "second try").await?;
    let texts = wait_for_sent_texts(&world, 5).await?;
    for (text, expected) in [(&texts[3], "refused message"), (&texts[4], "second try")] {
        let (earlier, message) = split_earlier_conversation(text);
        assert!(earlier.contains("turn one"), "{earlier}");
        assert_eq!(message, expected);
    }
    wait_for_answers(&pty, "answered", 3).await?;
    type_line(&pty, "third message").await?;
    assert_eq!(wait_for_sent_texts(&world, 6).await?[5], "third message");
    exit_success(pty, "refused branch TUI").await?;
    Ok(())
}

fn of_worker(scope: &str, update: serde_json::Value) -> Event {
    Event::OrchestrationUpdate {
        session_id: scope.to_owned(),
        update,
    }
}

fn long_conversation_with_a_worker(lead: Uuid, cwd: &str) -> Vec<Event> {
    let lead = lead.to_string();
    let said = |scope: &str, tier: &str, text: String| {
        of_worker(
            scope,
            json!({"sessionUpdate": "agent_message_chunk", "tier": tier, "content": {"type": "text", "text": text}}),
        )
    };
    let worker_state = |state: serde_json::Value| {
        of_worker(
            &lead,
            json!({
                "sessionUpdate": "subagent_update", "sessionId": "scout-handle", "worker_name": "scout",
                "parent_session_id": lead, "tier": "worker", "spawn_seq": 1, "state": state,
            }),
        )
    };
    let bound = Event::HarnessBound {
        harness_id: "main".to_owned(),
        native_session_id: "pty-session".to_owned(),
        cwd: Some(cwd.to_owned()),
        model_id: None,
        context_owed: None,
    };
    let turns = (1..=30).flat_map(|turn| {
        let turn_id = Uuid::new_v4();
        let submitted = serde_json::from_value(
            json!({"kind": "prompt_submitted", "text": format!("question {turn}"), "turn_id": turn_id}),
        )
        .expect("prompt event");
        let answer = format!("answer {turn} {}", "é".repeat(5_000));
        let tool = json!({
            "sessionUpdate": "tool_call", "toolCallId": format!("tool-{turn}"),
            "title": format!("Read file {turn}"), "status": "in_progress",
        });
        let tool_ended = json!({
            "sessionUpdate": "tool_call_update", "toolCallId": format!("tool-{turn}"), "status": "completed",
        });
        [
            submitted,
            of_worker(&lead, tool),
            of_worker(&lead, tool_ended),
            worker_state(json!({"state": "running"})),
            said("scout-handle", "worker", format!("private worker words {turn}")),
            worker_state(json!({"state": "idle", "stopReason": "end_turn"})),
            said(&lead, "lead", answer),
            Event::PromptFinished {
                turn_id: Some(turn_id),
            },
        ]
    });
    std::iter::once(bound).chain(turns).collect()
}

#[tokio::test]
async fn a_branch_holds_only_the_words_of_the_lead_within_the_size_of_a_prompt()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = recorded_echo(&world);
    scenario.version = FakeVersion::V1;
    world.seed_fake_harness("main", &scenario);
    let source = Uuid::new_v4();
    let cwd = dunce::canonicalize(&world.workspace)?.display().to_string();
    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    store.create(source, &cwd).await?;
    store
        .append_batch(source, long_conversation_with_a_worker(source, &cwd))
        .await?;
    drop(store);

    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &[
            "--continue".into(),
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        world.root.path(),
        COLS,
        ROWS,
    )?;
    wait_screen(&pty, COMPOSER, 15).await?;
    type_line(&pty, "/fork").await?;
    wait_screen(&pty, ", a copy of the previous one", 10).await?;
    assert!(sent_texts(&world).is_empty(), "{:?}", sent_texts(&world));
    let message = "ünterwegs ".repeat(50);
    type_line(&pty, message.trim()).await?;
    wait_for_answers(&pty, "answered", 1).await?;
    let texts = wait_for_sent_texts(&world, 1).await?;
    exit_success(pty, "large branch TUI").await?;

    assert!(texts[0].len() <= 100_000, "{} bytes", texts[0].len());
    assert!(texts[0].len() > 60_000, "{} bytes", texts[0].len());
    let (earlier, sent) = split_earlier_conversation(&texts[0]);
    assert_eq!(sent, message.trim());
    assert!(earlier.contains("question 1\n"), "{earlier}");
    assert!(earlier.contains("answer 30 "), "{earlier}");
    assert!(earlier.contains("earlier turns omitted]"), "{earlier}");
    assert!(!earlier.contains("private worker words"), "{earlier}");

    let lineage = session_lineage(&world.data_dir).await?;
    let branch = lineage
        .iter()
        .find(|row| row.parent_session_id.is_some())
        .context("no branch")?;
    let events = world.replay_events(&branch.logical_session_id, None).await;
    let rows = serde_json::to_string(&events)?;
    assert!(!rows.contains(&source.to_string()), "old id in {rows}");
    assert!(!rows.contains("private worker words"));
    let states: Vec<_> = events
        .iter()
        .filter(|row| row["update"]["sessionUpdate"] == "subagent_update")
        .collect();
    assert_eq!(states.len(), 1, "{states:?}");
    assert_eq!(states[0]["update"]["state"]["stopReason"], "end_turn");
    assert!(rows.contains("answer 30 "));
    Ok(())
}

#[tokio::test]
async fn a_worker_that_was_still_running_is_cancelled_in_a_branch() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let [source, branch] = [Uuid::new_v4(), Uuid::new_v4()];
    let cwd = world.workspace.display().to_string();
    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    store.create(source, &cwd).await?;
    let events = long_conversation_with_a_worker(source, &cwd);
    let while_it_runs = events.into_iter().take(6).collect();
    store.append_batch(source, while_it_runs).await?;
    let new = NewBranch {
        id: branch,
        point: BranchPoint::end_of(source),
        cwd: &cwd,
    };
    let copied = store.create_branch(new, Vec::new()).await?;
    let copied = serde_json::to_value(&copied[..])?;
    let ends: Vec<_> = copied
        .as_array()
        .context("no events")?
        .iter()
        .filter_map(|event| event["update"]["state"]["stopReason"].as_str())
        .collect();
    assert_eq!(ends, ["cancelled"], "{copied:#}");
    Ok(())
}
