use std::time::Duration;

use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeOptionSpec, FakeVersion, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::interactive::InteractiveRun;
use acpc_e2e::orchestration_support::read_jsonl;
use acpc_e2e::process_control::{kill_process, process_alive};
use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::elicitation::{ElicitationCard, FormOutcome};
use acpc_protocol::events::{Event, SessionEvent};
use anyhow::Context;
use serde_json::json;
use uuid::Uuid;

pub(crate) fn recovery_scenario(world: &AcpcWorld, version: FakeVersion) -> Scenario {
    let mut scenario = standard_scenario(world, version);
    scenario.session_id = "recoverable-session".into();
    scenario.prompt_at_most_once = false;
    scenario.repeat_last_prompt = true;
    scenario.records_file = Some(world.path("recovery-records.jsonl").display().to_string());
    scenario.record_prompts = true;
    scenario.record_session_params = true;
    scenario.controls.modes = ["ask", "acceptEdits"]
        .map(|mode| FakeOptionSpec {
            value: mode.into(),
            name: mode.into(),
            description: None,
            group: None,
        })
        .into();
    scenario.controls.current_mode = "ask".into();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("answer:{{prompt_text}}"), finish()],
    }];
    if version == FakeVersion::V2 {
        scenario.attach = Some(AttachScript {
            expect_session_id: Some("recoverable-session".into()),
            steps: vec![
                Step::State {
                    state: "idle".into(),
                    stop_reason: None,
                },
                finish(),
            ],
            ..AttachScript::default()
        });
    }
    scenario
}

async fn kill_fake_harness(world: &AcpcWorld) {
    let pid = std::fs::read_to_string(&world.pid_file)
        .expect("fake harness pid file")
        .trim()
        .parse::<u32>()
        .expect("fake harness pid");
    assert!(process_alive(pid), "fake harness was already stopped");
    assert!(kill_process(pid), "failed to kill fake harness");
    for _ in 0..100 {
        if !process_alive(pid) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
}

async fn wait_for_finished_turn(world: &AcpcWorld) -> anyhow::Result<()> {
    const FINISHED_TURNS: &str =
        "SELECT COUNT(*) FROM session_events WHERE kind = 'prompt_finished'";
    tokio::time::timeout(Duration::from_secs(10), async {
        while db::scalar_count(&world.data_dir, FINISHED_TURNS).await? == 0 {
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
        Ok(())
    })
    .await?
}

fn assert_harness_got_each_prompt_once(world: &AcpcWorld, version: FakeVersion) {
    let rows = read_jsonl(&world.path("recovery-records.jsonl"));
    let prompts: Vec<_> = rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("prompt"))
        .collect();
    if version == FakeVersion::V2 {
        assert_eq!(prompts.len(), 2, "{rows:?}");
        assert_eq!(
            rows.iter()
                .filter(|row| row["kind"].as_str() == Some("session_attach"))
                .count(),
            1,
            "{rows:?}"
        );
    } else {
        assert_eq!(prompts.len(), 3, "{rows:?}");
        let handoff = prompts[1]["text"].as_str().unwrap_or_default();
        assert!(handoff.contains("first"), "{handoff}");
        assert!(handoff.contains("answer:first"), "{handoff}");
    }
    assert!(
        prompts
            .iter()
            .any(|row| row["text"].as_str() == Some("second")),
        "{rows:?}"
    );
}

async fn idle_recovery_case(version: FakeVersion) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = recovery_scenario(&world, version);
    world.seed_fake_harness("recoverable", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "recoverable", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.write_line("first").await.expect("write first");
    run.wait_stdout_text("answer:first", 10)
        .await
        .expect("first answer streamed");
    wait_for_finished_turn(&world).await?;
    kill_fake_harness(&world).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    run.write_line("second").await.expect("write second");
    run.wait_stdout_text("answer:second", 15)
        .await
        .expect("second answer recovered");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_eq!(code, Some(0), "recovery run failed: {}", run.stderr_text());
    assert!(
        !run.stderr_text().contains("The session stopped:"),
        "idle death terminated the logical session: {}",
        run.stderr_text()
    );
    world.assert_clean_fixture();
    assert_harness_got_each_prompt_once(&world, version);
    let stderr = run.stderr_text();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).context("missing session id")?;
    let events = world.replay_events(&session_id, None).await;
    assert_eq!(
        events
            .iter()
            .filter(|event| event["kind"].as_str() == Some("prompt_finished"))
            .count(),
        2,
        "{events:?}"
    );
    assert!(
        events.iter().any(|event| {
            event["kind"].as_str() == Some("agent_update")
                && event["update"]["sessionUpdate"].as_str() == Some("session_notice")
        }),
        "disconnect notice missing: {events:?}"
    );
    Ok(())
}

#[tokio::test]
async fn idle_harness_death_native_resumes_on_next_prompt_v2() -> anyhow::Result<()> {
    idle_recovery_case(FakeVersion::V2).await
}

#[tokio::test]
async fn idle_harness_death_semantically_recovers_on_next_prompt_v1() -> anyhow::Result<()> {
    idle_recovery_case(FakeVersion::V1).await
}

fn dangling_events(
    session: Uuid,
    completed_turn: Uuid,
    submitted_turn: Uuid,
    queued_turn: Uuid,
    permission: Uuid,
    elicitation: Uuid,
) -> Vec<Event> {
    vec![
        Event::PromptSubmitted {
            text: "completed".into(),
            turn_id: Some(completed_turn),
            source_turn_id: None,
            steered: false,
            research: None,
        },
        Event::PromptFinished {
            turn_id: Some(completed_turn),
        },
        Event::PromptSubmitted {
            text: "interrupted".into(),
            turn_id: Some(submitted_turn),
            source_turn_id: None,
            steered: false,
            research: None,
        },
        Event::PromptSubmitted {
            text: "anonymous".into(),
            turn_id: None,
            source_turn_id: None,
            steered: false,
            research: None,
        },
        Event::PromptQueued {
            turn_id: queued_turn,
            text: "queued".into(),
            research: None,
        },
        Event::PermissionRequested {
            card: PermissionCard {
                decision_id: permission,
                title: "run command".into(),
                can_approve: true,
                can_deny: true,
                can_always_this_session: true,
                web_for_research: false,
                origin: None,
                content: Vec::new(),
                always_applies_to: None,
            },
        },
        Event::ElicitationRequested {
            card: ElicitationCard {
                decision_id: elicitation,
                message: "answer needed".into(),
            },
        },
        Event::OrchestrationUpdate {
            session_id: session.to_string(),
            update: json!({
                "sessionUpdate":"subagent_update",
                "sessionId":"finished-worker",
                "title":"finished worker",
                "state":{"state":"idle","stopReason":"completed"},
            }),
        },
        Event::OrchestrationUpdate {
            session_id: session.to_string(),
            update: json!({
                "sessionUpdate":"subagent_update",
                "sessionId":"orphaned-worker",
                "title":"orphaned worker",
                "state":{"state":"running"},
            }),
        },
    ]
}

async fn seed_running_assignment(
    connection: &turso::Connection,
    session: Uuid,
) -> anyhow::Result<()> {
    connection
        .execute(
            "INSERT INTO subagent_assignments (handle, session_id, parent_scope, tier, worker_name, spawn_seq, harness_id, native_session_id, task_text, attempt, status, failure_class, last_summary, outcome_consumed, created_at_ms, updated_at_ms, ended_at_ms) VALUES ('orphaned-worker', ?1, 'root', 'worker', 'helper', 1, 'worker', 'native-child', 'interrupted task', 1, 'running', NULL, 'partial worker progress', 0, 1, 1, NULL)",
            [session.to_string()],
        )
        .await?;
    Ok(())
}

fn assert_only_dangling_turns_failed(
    events: &[SessionEvent],
    submitted_turn: Uuid,
    completed_turn: Uuid,
) {
    let failures: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.event {
            Event::PromptFailed { turn_id, reason } => Some((*turn_id, reason.clone())),
            _ => None,
        })
        .collect();
    assert_eq!(failures.len(), 2, "{events:?}");
    assert!(failures.iter().any(|(turn_id, reason)| {
        *turn_id == Some(submitted_turn) && reason.as_deref() == Some("interrupted_by_crash")
    }));
    assert!(failures.iter().any(|(turn_id, reason)| {
        turn_id.is_none() && reason.as_deref() == Some("interrupted_by_crash")
    }));
    assert!(
        !failures
            .iter()
            .any(|(turn_id, _)| *turn_id == Some(completed_turn)),
        "completed turn was rewritten: {events:?}"
    );
}

fn assert_only_running_worker_orphaned(events: &[SessionEvent]) {
    let orphaned: Vec<_> = events
        .iter()
        .filter_map(|event| match &event.event {
            Event::OrchestrationUpdate { update, .. }
                if update["sessionUpdate"].as_str() == Some("subagent_update")
                    && update["sessionId"].as_str() == Some("orphaned-worker") =>
            {
                Some(update)
            }
            _ => None,
        })
        .collect();
    assert!(
        orphaned.iter().any(|update| {
            update["state"]["state"].as_str() == Some("idle")
                && update["state"]["stopReason"].as_str() == Some("orphaned")
        }),
        "running subagent was not orphaned: {events:?}"
    );
    assert!(
        !events.iter().any(|event| match &event.event {
            Event::OrchestrationUpdate { update, .. } => {
                update["sessionId"].as_str() == Some("finished-worker")
                    && update["state"]["stopReason"].as_str() == Some("orphaned")
            }
            _ => false,
        }),
        "terminal subagent was rewritten: {events:?}"
    );
}

#[tokio::test]
async fn startup_reconciliation_closes_dangling_work_without_rewriting_completed_history()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let store = db::open_store(&world.data_dir).await?;
    let session = Uuid::new_v4();
    store
        .create(
            session,
            world.workspace.to_str().context("workspace is not UTF-8")?,
        )
        .await?;
    let completed_turn = Uuid::new_v4();
    let submitted_turn = Uuid::new_v4();
    let queued_turn = Uuid::new_v4();
    let permission = Uuid::new_v4();
    let elicitation = Uuid::new_v4();
    let connection = db::connect(&world.data_dir).await?;
    seed_running_assignment(&connection, session).await?;
    store
        .append_batch(
            session,
            dangling_events(
                session,
                completed_turn,
                submitted_turn,
                queued_turn,
                permission,
                elicitation,
            ),
        )
        .await?;
    let lease = store
        .try_claim(session)
        .await?
        .context("fresh session was unexpectedly leased")?;
    let unsent = store.take_waiting_prompts(session).await?;
    assert_eq!(unsent.len(), 1, "{unsent:?}");
    assert!(store.take_waiting_prompts(session).await?.is_empty());
    let events = store.replay(session, 0).await?;
    assert_only_dangling_turns_failed(&events, submitted_turn, completed_turn);
    assert!(events.iter().any(|event| matches!(
        &event.event,
        Event::QueuedPromptDiscarded { turn_id } if *turn_id == queued_turn
    )));
    assert!(events.iter().any(|event| matches!(
        &event.event,
        Event::PermissionWithdrawn { decision_id } if *decision_id == permission
    )));
    assert!(events.iter().any(|event| matches!(
        &event.event,
        Event::ElicitationResolved { decision_id, outcome, .. }
            if *decision_id == elicitation && matches!(*outcome, FormOutcome::Cancelled)
    )));
    assert_only_running_worker_orphaned(&events);
    let mut rows = connection
        .query(
            "SELECT status, failure_class, outcome_consumed, ended_at_ms FROM subagent_assignments WHERE handle = 'orphaned-worker'",
            (),
        )
        .await?;
    let row = rows
        .next()
        .await?
        .context("assignment ledger row missing")?;
    assert_eq!(row.get::<String>(0)?, "orphaned");
    assert_eq!(
        row.get::<Option<String>>(1)?,
        Some("transient_crash".into())
    );
    assert_eq!(row.get::<i64>(2)?, 0);
    assert!(row.get::<Option<i64>>(3)?.is_some());
    drop(lease);
    Ok(())
}

#[tokio::test]
async fn contended_history_writer_retries_and_preserves_chunk_order() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let pieces = (0..12)
        .map(|index| format!("part-{index:02}-"))
        .collect::<Vec<_>>();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompt_at_most_once = false;
    scenario.prompts = vec![PromptScript {
        expect_text: Some("durable".into()),
        ack: None,
        steps: vec![
            Step::Chunks {
                pieces: pieces.clone(),
                message_id: Some("durable-message".into()),
            },
            finish(),
        ],
    }];
    world.seed_fake_harness("durable", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.args(["--harness", "durable", "--cwd", &workspace]);
    let mut run = InteractiveRun::spawn(command).expect("spawn interactive acpc");
    run.wait_stderr_count("Session: ", 1, 10)
        .await
        .expect("interactive session did not initialize");
    let connection = db::connect(&world.data_dir).await?;
    connection.execute("BEGIN IMMEDIATE", ()).await?;
    run.write_line("durable")
        .await
        .expect("write durable prompt");
    tokio::time::sleep(Duration::from_millis(500)).await;
    connection.execute("COMMIT", ()).await?;
    let expected: String = pieces.concat();
    run.wait_stdout_text(&expected, 10)
        .await
        .expect("durable chunks did not stream after contention");
    run.close_stdin();
    let code = run.wait_exit(15).await.expect("exit");
    assert_eq!(code, Some(0), "contended run failed: {}", run.stderr_text());
    world.assert_clean_fixture();
    let stderr = run.stderr_text();
    let session_id = acpc_e2e::session_id_from_stderr(&stderr).context("missing session id")?;
    let events = world.replay_events(&session_id, None).await;
    let chunks: Vec<&str> = events
        .iter()
        .filter(|event| {
            event["kind"].as_str() == Some("agent_update")
                && event["update"]["sessionUpdate"].as_str() == Some("agent_message_chunk")
        })
        .filter_map(|event| event["update"]["content"]["text"].as_str())
        .collect();
    assert_eq!(
        chunks,
        pieces.iter().map(String::as_str).collect::<Vec<_>>()
    );
    Ok(())
}
