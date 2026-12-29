use std::time::Duration;

use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::{AttachScript, FakeVersion, PromptScript, Step, finish, text};
use acpc_e2e::process::CliSession;
use acpc_protocol::events::Event;
use serde_json::{Value, json};
use tokio::time::timeout;
use uuid::Uuid;

fn workspace_path(world: &AcpcWorld) -> anyhow::Result<String> {
    dunce::canonicalize(&world.workspace)?
        .into_os_string()
        .into_string()
        .map_err(|_| anyhow::anyhow!("workspace must be UTF-8"))
}

fn assert_contiguous(events: &[Value], session_id: &str) {
    assert!(!events.is_empty());
    for (index, event) in events.iter().enumerate() {
        assert_eq!(event["logical_session_id"], session_id);
        assert_eq!(event["seq"], json!(index as i64 + 1));
    }
}

#[tokio::test]
async fn stress_two_clients_claim_one_session_and_release_the_lease_on_exit() -> anyhow::Result<()>
{
    let world = AcpcWorld::new();
    let cwd = workspace_path(&world)?;
    let mut fixture = standard_scenario(&world, FakeVersion::V1);
    fixture.capabilities.load = true;
    fixture.forbid_session_new = true;
    fixture.attach = Some(AttachScript {
        expect_session_id: Some(fixture.session_id.clone()),
        forbid_replay_from: true,
        expect_replay_from: None,
        require_file: None,
        steps: vec![finish()],
    });
    fixture.prompts = vec![PromptScript {
        steps: vec![text("lease fixture answer"), finish()],
        ..PromptScript::default()
    }];
    world.seed_fake_harness("lease", &fixture);
    let id = Uuid::new_v4();
    let store = open_store(&world.data_dir).await?;
    store.create(id, &cwd).await?;
    store
        .append(
            id,
            Event::HarnessBound {
                harness_id: "lease".into(),
                native_session_id: fixture.session_id,
                cwd: Some(cwd),
                model_id: None,
                context_owed: None,
            },
        )
        .await?;
    drop(store);

    let session_id = id.to_string();
    let launch = || {
        let mut command = world.command();
        command
            .current_dir(&world.workspace)
            .args(["--plain", "--resume", &session_id]);
        CliSession::spawn_command(command)
    };
    let first = launch()?;
    let second = launch()?;
    let ready = format!("Session: {session_id}");
    let first_won = tokio::select! {
        result = first.wait_stderr(&ready, 1, 10) => { result?; true }
        result = second.wait_stderr(&ready, 1, 10) => { result?; false }
    };
    let (mut winner, loser) = if first_won {
        (first, second)
    } else {
        (second, first)
    };
    let refused = loser.wait_exit(5).await?;
    assert!(!refused.success(), "both clients claimed the session");
    assert!(
        refused
            .stderr
            .contains("the session is open in another acpc"),
        "unexpected lease refusal: {}",
        refused.stderr
    );
    assert!(!refused.stderr.contains(&ready));
    winner.send_line("winning client").await?;
    winner.wait_stdout("lease fixture answer", 1, 10).await?;
    let completed = winner.wait_exit(10).await?;
    assert!(
        completed.success(),
        "winning client failed: {}",
        completed.stderr
    );

    let reacquired = world
        .run_in(
            &["--resume", &session_id, "--prompt", "after lease released"],
            &world.workspace,
            10,
        )
        .await;
    assert!(
        reacquired.success(),
        "lease was not released: {reacquired:?}"
    );
    assert_eq!(reacquired.stdout, "lease fixture answer");
    assert_eq!(
        reacquired.session_id().as_deref(),
        Some(session_id.as_str())
    );
    let events = world.replay_events(&session_id, None).await;
    assert_contiguous(&events, &session_id);
    let prompts: Vec<_> = events
        .iter()
        .filter(|event| event["kind"] == "prompt_submitted")
        .map(|event| &event["text"])
        .collect();
    assert_eq!(
        prompts,
        [&json!("winning client"), &json!("after lease released")]
    );
    world.assert_clean_fixture();
    Ok(())
}

fn history_chunk(index: usize) -> Event {
    Event::AgentUpdate {
        update: json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":format!("history-{index}")}}),
    }
}

#[tokio::test]
async fn stress_lagged_history_subscriber_recovers_all_sequences() -> anyhow::Result<()> {
    const BATCHES: usize = 160;
    const PER_BATCH: usize = 8;
    let world = AcpcWorld::new();
    let store = open_store(&world.data_dir).await?;
    let id = Uuid::new_v4();
    let created = store.create(id, &workspace_path(&world)?).await?;
    let _lease = store.try_claim(id).await?.expect("history writer's lease");
    let mut subscription = store.subscribe(id, created.seq).await?;
    timeout(Duration::from_secs(20), async {
        for batch in 0..BATCHES {
            let first = batch * PER_BATCH;
            let events = (first..first + PER_BATCH).map(history_chunk).collect();
            store.append_batch(id, events).await?;
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;

    let mut next_index = 0;
    let total = BATCHES * PER_BATCH;
    timeout(Duration::from_secs(10), async {
        while next_index < total {
            let events = subscription.next_batch().await?;
            assert!(!events.is_empty());
            for record in events.iter() {
                assert!(next_index < total, "duplicate history after catch-up");
                assert_eq!(record.logical_session_id, id);
                assert_eq!(record.seq, created.seq + next_index as i64 + 1);
                let Event::AgentUpdate { update } = &record.event else {
                    anyhow::bail!("unexpected history event: {:?}", record.event);
                };
                assert_eq!(update["content"]["text"], format!("history-{next_index}"));
                next_index += 1;
            }
        }
        Ok::<(), anyhow::Error>(())
    })
    .await??;
    let committed = store.append(id, history_chunk(total)).await?;
    let tail = timeout(Duration::from_secs(5), subscription.next_batch()).await??;
    assert_eq!(tail.len(), 1);
    assert_eq!(tail[0].seq, committed.seq);
    assert_eq!(tail[0].seq, created.seq + total as i64 + 1);
    Ok(())
}

#[tokio::test]
async fn stress_bursty_harness_text_is_committed_without_loss() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut fixture = standard_scenario(&world, FakeVersion::V2);
    let pieces: Vec<String> = (0..1_250)
        .map(|index| format!("piece-{index:04}|{}|", "x".repeat(64)))
        .collect();
    let expected = pieces.concat();
    fixture.prompts = vec![PromptScript {
        expect_text: Some("stream the fixture burst".into()),
        ack: None,
        steps: vec![
            Step::Chunks {
                pieces,
                message_id: None,
            },
            finish(),
        ],
    }];
    world.seed_fake_harness("burst", &fixture);
    let completed = world.prompt("burst", "stream the fixture burst").await;
    assert!(
        completed.success(),
        "burst CLI failed: {}",
        completed.stderr
    );
    assert!(
        completed.stdout == expected,
        "CLI lost burst text (got {} bytes, expected {})",
        completed.stdout.len(),
        expected.len()
    );
    let session_id = completed.session_id().expect("burst session ID");
    let events = world.replay_events(&session_id, None).await;
    assert_contiguous(&events, &session_id);
    let persisted: String = events
        .iter()
        .filter(|event| {
            event["kind"] == "agent_update"
                && event["update"]["sessionUpdate"] == "agent_message_chunk"
        })
        .filter_map(|event| event["update"]["content"]["text"].as_str())
        .collect();
    assert!(
        persisted == expected,
        "replay lost burst text (got {} bytes, expected {})",
        persisted.len(),
        expected.len()
    );
    assert_eq!(events.last().expect("events")["kind"], "prompt_finished");
    world.assert_clean_fixture();
    Ok(())
}
