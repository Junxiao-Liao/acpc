use acpc_e2e::acpc_world::{AcpcWorld, parse_jsonl, standard_scenario};
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Step, finish};
use acpc_e2e::process::CliSession;
use futures_util::future::join_all;
use serde_json::{Value, json};

const SESSION_WRITERS: usize = 4;
const CONFIG_WRITERS: usize = 4;
const CONFIG_ITERATIONS: usize = 3;
const REPLAY_READERS: usize = 2;
const REPLAY_ITERATIONS: usize = 6;
const PIECES_PER_SESSION: usize = 160;
const WRITER_TIMEOUT_SECS: u64 = 30;
const PROCESS_TIMEOUT_SECS: u64 = 15;

fn writer_harness(index: usize) -> String {
    format!("wal-writer-{index}")
}

fn prompt_text(index: usize) -> String {
    format!("stream wal burst {index}")
}

fn pieces_for(index: usize) -> Vec<String> {
    (0..PIECES_PER_SESSION)
        .map(|piece| format!("w{index}-{piece:04}|{}|", "x".repeat(48)))
        .collect()
}

fn config_harness(writer: usize, iteration: usize) -> String {
    format!("wal-cfg-{writer}-{iteration}")
}

fn config_env_key(writer: usize, iteration: usize) -> String {
    format!("WAL_CFG_KEY_{writer}_{iteration}")
}

fn config_env_value(writer: usize, iteration: usize) -> String {
    format!("value-{writer}-{iteration}")
}

fn assert_no_busy_text(stderr: &str, label: &str) {
    let lowered = stderr.to_ascii_lowercase();
    for needle in [
        "sqlite_busy",
        "database is locked",
        "database is busy",
        "table is locked",
        "write-write conflict",
        "snapshot is stale",
        "locked by another process",
    ] {
        assert!(
            !lowered.contains(needle),
            "{label}: stderr contains {needle:?}: {stderr}"
        );
    }
}

fn assert_contiguous(rows: &[Value], session_id: &str, label: &str) {
    assert!(
        !rows.is_empty(),
        "{label}: replayed no events for {session_id}"
    );
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(
            row["logical_session_id"], session_id,
            "{label}: row {index} belongs to another session"
        );
        assert_eq!(
            row["seq"],
            json!(index as i64 + 1),
            "{label}: row {index} broke the contiguous sequence"
        );
    }
}


fn assert_writer_outcomes(writer_outcomes: &[acpc_e2e::process::CliOutcome]) {
    for (index, outcome) in writer_outcomes.iter().enumerate() {
        let label = format!("session writer {index}");
        assert!(
            outcome.success(),
            "{label} exited nonzero: {}",
            outcome.stderr
        );
        assert_no_busy_text(&outcome.stderr, &label);
        let expected = pieces_for(index).concat();
        assert!(
            outcome.stdout == expected,
            "{label} lost streamed text (got {} bytes, expected {})",
            outcome.stdout.len(),
            expected.len()
        );
    }
}

fn assert_config_outcomes(config_outcomes: &[Vec<(String, acpc_e2e::acpc_world::Completed)>]) {
    for outcomes in &config_outcomes {
        for (id, outcome) in outcomes {
            assert!(
                outcome.success(),
                "config writer for {id} exited nonzero: {}",
                outcome.stderr
            );
            assert_no_busy_text(&outcome.stderr, id);
        }
    }
}

fn assert_replay_outcomes(replay_outcomes: &[Vec<(String, acpc_e2e::acpc_world::Completed)>]) {
    for (reader, outcomes) in replay_outcomes.iter().enumerate() {
        for (iteration, (target, outcome)) in outcomes.iter().enumerate() {
            let label = format!("replay reader {reader} iteration {iteration}");
            assert!(
                outcome.success(),
                "{label} exited nonzero: {}",
                outcome.stderr
            );
            assert_no_busy_text(&outcome.stderr, &label);
            assert_contiguous(&parse_jsonl(&outcome.stdout), target, &label);
        }
    }
}

async fn assert_persisted_replays(world: &AcpcWorld, session_ids: &[String]) {
    for (index, session_id) in session_ids.iter().enumerate() {
        let label = format!("session writer {index} replay");
        let events = world.replay_events(session_id, None).await;
        assert_contiguous(&events, session_id, &label);
        let persisted: String = events
            .iter()
            .filter(|event| {
                event["kind"] == "agent_update"
                    && event["update"]["sessionUpdate"] == "agent_message_chunk"
            })
            .filter_map(|event| event["update"]["content"]["text"].as_str())
            .collect();
        let expected = pieces_for(index).concat();
        assert!(
            persisted == expected,
            "{label} lost burst text (got {} bytes, expected {})",
            persisted.len(),
            expected.len()
        );
        assert_eq!(
            events.last().expect("committed events")["kind"],
            "prompt_finished",
            "{label} did not commit the finishing boundary"
        );
    }
}

async fn assert_config_rows(world: &AcpcWorld) -> anyhow::Result<()> {
    let store = open_store(&world.data_dir).await?;
    let harnesses = store.list_harnesses().await?;
    for writer in 0..CONFIG_WRITERS {
        for iteration in 0..CONFIG_ITERATIONS {
            let id = config_harness(writer, iteration);
            let harness = harnesses
                .get(&id)
                .unwrap_or_else(|| panic!("harness config row {id} was lost"));
            assert_eq!(harness.command, "/bin/true");
            assert_eq!(
                harness
                    .env
                    .get(&config_env_key(writer, iteration))
                    .map(String::as_str),
                Some(config_env_value(writer, iteration).as_str())
            );
        }
    }
    for index in 0..SESSION_WRITERS {
        assert!(
            harnesses.contains_key(&writer_harness(index)),
            "seeded writer harness {} was lost",
            writer_harness(index)
        );
    }
    drop(store);
    Ok(())
}

#[tokio::test]
async fn multiprocess_wal_writes_keep_zero_busy_errors_and_monotonic_seqs() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for index in 0..SESSION_WRITERS {
        let mut fixture = standard_scenario(&world, FakeVersion::V2);
        fixture.prompts = vec![PromptScript {
            expect_text: Some(prompt_text(index)),
            ack: None,
            steps: vec![
                Step::Chunks {
                    pieces: pieces_for(index),
                    message_id: None,
                },
                finish(),
            ],
        }];
        world.seed_fake_harness(&writer_harness(index), &fixture);
    }

    let workspace = world.workspace.display().to_string();
    let mut writers = Vec::new();
    for index in 0..SESSION_WRITERS {
        let mut command = world.command();
        command.current_dir(&world.workspace).args([
            "--harness".to_owned(),
            writer_harness(index),
            "--cwd".to_owned(),
            workspace.clone(),
            "--prompt".to_owned(),
            prompt_text(index),
        ]);
        writers.push(CliSession::spawn_command(command)?);
    }
    let mut session_ids = Vec::new();
    for writer in &writers {
        session_ids.push(writer.wait_session_id(10).await?.to_string());
    }

    let config_runs = join_all((0..CONFIG_WRITERS).map(|writer| {
        let world = &world;
        async move {
            let mut outcomes = Vec::new();
            for iteration in 0..CONFIG_ITERATIONS {
                let id = config_harness(writer, iteration);
                let env = format!(
                    "{}={}",
                    config_env_key(writer, iteration),
                    config_env_value(writer, iteration)
                );
                let outcome = world
                    .run(
                        &["harness", "add", &id, "/bin/true", "--env", &env],
                        PROCESS_TIMEOUT_SECS,
                    )
                    .await;
                outcomes.push((id, outcome));
            }
            outcomes
        }
    }));

    let replay_runs = join_all((0..REPLAY_READERS).map(|reader| {
        let world = &world;
        let session_ids = &session_ids;
        async move {
            let mut outcomes = Vec::new();
            for iteration in 0..REPLAY_ITERATIONS {
                let target = session_ids[(reader + iteration) % session_ids.len()].clone();
                let outcome = world
                    .run(&["--replay", &target], PROCESS_TIMEOUT_SECS)
                    .await;
                outcomes.push((target, outcome));
            }
            outcomes
        }
    }));

    let writer_waits = async {
        let mut outcomes = Vec::new();
        for writer in writers {
            outcomes.push(writer.wait_exit(WRITER_TIMEOUT_SECS).await?);
        }
        Ok::<_, anyhow::Error>(outcomes)
    };

    let (writer_outcomes, config_outcomes, replay_outcomes) =
        tokio::join!(writer_waits, config_runs, replay_runs);
    let writer_outcomes = writer_outcomes?;

    assert_writer_outcomes(&writer_outcomes);
    assert_config_outcomes(&config_outcomes);
    assert_replay_outcomes(&replay_outcomes);
    assert_persisted_replays(&world, &session_ids).await;
    assert_config_rows(&world).await?;
    world.assert_clean_fixture();
    Ok(())
}
