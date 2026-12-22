mod tui_support;

use std::path::Path;
use std::time::{Duration, Instant};

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    AttachScript, PermissionStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::pty::{PtySession, PtySessionHandle};
use serde_json::{Value, json};
use tui_support::{exit_tui, plain_output, plain_text, settle, wait_screen};
use uuid::Uuid;

const PAGE_UP: &[u8] = b"\x1b[5~";

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .unwrap_or(0)
}

fn canonical_workspace(world: &AcpcWorld) -> String {
    std::fs::canonicalize(&world.workspace)
        .unwrap_or_else(|_| world.workspace.clone())
        .display()
        .to_string()
}

fn resume_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("sess-single");
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.attach = Some(AttachScript {
        expect_session_id: Some("sess-single".into()),
        steps: vec![
            Step::State {
                state: "idle".into(),
                stop_reason: None,
            },
            finish(),
        ],
        ..AttachScript::default()
    });
    scenario
}

fn echo_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = Scenario::v2().named("pty-mock").session("sess-single");
    scenario.emit_session_new_idle = false;
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.pid_file = Some(world.pid_file.display().to_string());
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("echo(model-alpha): {{prompt_text}}"), finish()],
    }];
    scenario
}

fn spawn_tui(world: &AcpcWorld, extra_args: &[&str]) -> anyhow::Result<PtySessionHandle> {
    let mut args = vec![
        "--cwd".to_owned(),
        world.workspace.display().to_string(),
        "--data-dir".to_owned(),
        world.data_dir.display().to_string(),
    ];
    args.extend(extra_args.iter().map(|arg| (*arg).to_owned()));
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &args,
        &[],
        &world.workspace,
        110,
        32,
    )
}

fn tail_slice(text: &str, len: usize) -> &str {
    let mut start = text.len().saturating_sub(len);
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}

async fn wait_output(
    pty: &PtySessionHandle,
    needle: &str,
    timeout_secs: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        let output = plain_output(pty);
        if output.contains(needle) {
            return Ok(());
        }
        if Instant::now() >= deadline {
            anyhow::bail!(
                "timed out waiting for output {needle:?}; screen:\n{}",
                pty.screen_text()
            );
        }
        settle(50).await;
    }
}

fn agent_update(update: Value) -> Value {
    json!({"kind": "agent_update", "update": update})
}

async fn insert_seed(
    data_dir: &Path,
    session_id: &str,
    cwd: &str,
    created_at_ms: i64,
    events: Vec<Value>,
) -> anyhow::Result<()> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    connection
        .execute(
            "INSERT INTO sessions (logical_session_id, cwd, created_at_ms) VALUES (?, ?, ?)",
            (session_id, cwd, created_at_ms),
        )
        .await?;
    let mut rows: Vec<(i64, String, String)> = Vec::new();
    for (index, payload) in events.iter().enumerate() {
        let seq = index as i64 + 1;
        let kind = payload
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("agent_update")
            .to_owned();
        let serialized = serde_json::to_string(payload)?;
        rows.push((seq, kind, serialized));
    }
    connection.execute("BEGIN IMMEDIATE", ()).await?;
    let mut outcome = Ok(());
    for chunk in rows.chunks(1000) {
        let placeholders = chunk
            .iter()
            .map(|_| "(?, ?, ?, ?)")
            .collect::<Vec<_>>()
            .join(", ");
        let sql = format!(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES {placeholders}"
        );
        let mut params: Vec<turso::Value> = Vec::with_capacity(chunk.len() * 4);
        for (seq, kind, serialized) in chunk {
            params.push(turso::Value::Text(session_id.to_owned()));
            params.push(turso::Value::Integer(*seq));
            params.push(turso::Value::Text(kind.clone()));
            params.push(turso::Value::Text(serialized.clone()));
        }
        if let Err(error) = connection.execute(&sql, params).await {
            outcome = Err(error);
            break;
        }
    }
    match outcome {
        Ok(()) => {
            connection.execute("COMMIT", ()).await?;
        }
        Err(error) => {
            let _ = connection.execute("ROLLBACK", ()).await;
            return Err(error.into());
        }
    }
    Ok(())
}

async fn seed_history_boundary(data_dir: &Path, cwd: &str, count: i64) -> anyhow::Result<()> {
    let session_id = Uuid::new_v4().to_string();
    let mut events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
    ];
    for _seq in 3..(count - 1) {
        events.push(agent_update(
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}}),
        ));
    }
    events.push(agent_update(
        json!({"sessionUpdate": "agent_message", "content": {"type": "text", "text": format!("boundary-{count}")}}),
    ));
    events.push(json!({"kind": "prompt_finished"}));
    insert_seed(data_dir, &session_id, cwd, now_ms() + count, events).await
}

async fn seed_turn_history(
    data_dir: &Path,
    cwd: &str,
    turns: i64,
    bulky_first_turn: bool,
    stale_approval: bool,
) -> anyhow::Result<()> {
    let session_id = Uuid::new_v4().to_string();
    let mut events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
    ];
    for turn in 0..turns {
        let turn_id = Uuid::new_v4().to_string();
        events.push(json!({"kind": "prompt_submitted", "text": format!("question-{turn}"), "turn_id": turn_id}));
        if stale_approval && turn == 0 {
            events.push(json!({"kind": "permission_requested", "card": {
                "decision_id": Uuid::new_v4().to_string(),
                "title": "stale approval must not be actionable",
                "can_approve": true,
                "can_deny": true,
                "can_always_this_session": true,
            }}));
        }
        let chunks = if bulky_first_turn && turn == 0 {
            10000
        } else {
            1
        };
        for _ in 0..chunks {
            events.push(agent_update(
                json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}}),
            ));
        }
        events.push(agent_update(
            json!({"sessionUpdate": "agent_message", "content": {"type": "text", "text": format!("answer-{turn}")}}),
        ));
        events.push(json!({"kind": "prompt_finished", "turn_id": turn_id}));
    }
    insert_seed(data_dir, &session_id, cwd, now_ms(), events).await
}

async fn mutate_history_replacement(data_dir: &Path) -> anyhow::Result<()> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT logical_session_id, MAX(seq) FROM session_events GROUP BY logical_session_id",
            (),
        )
        .await?;
    let (session_id, mut seq) = {
        let row = rows
            .next()
            .await?
            .ok_or_else(|| anyhow::anyhow!("no seeded session events"))?;
        (row.get::<String>(0)?, row.get::<i64>(1)?)
    };
    drop(rows);
    let updates = [
        json!({"sessionUpdate": "agent_message", "messageId": "replace-me", "content": [{"type": "text", "text": "outdated replacement source"}]}),
        json!({"sessionUpdate": "tool_call", "toolCallId": "remove-tool", "title": "temporary tool", "status": "running"}),
        json!({"sessionUpdate": "agent_message", "messageId": "replace-me", "content": [{"type": "text", "text": "replacement survived tool"}]}),
        json!({"sessionUpdate": "agent_message", "messageId": "delete-me", "content": [{"type": "text", "text": "deleted message marker"}]}),
        json!({"sessionUpdate": "agent_message", "messageId": "delete-me", "content": null}),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "remove-tool", "status": "deleted"}),
    ];
    let mut statements = Vec::new();
    for update in updates {
        seq += 1;
        let payload = serde_json::to_string(&agent_update(update))?;
        statements.push(turso::BatchStatement::new(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?, ?, ?, ?)",
            (session_id.clone(), seq, "agent_update", payload),
        )?);
    }
    connection
        .transactional_batch(
            statements,
            turso::transaction::TransactionBehavior::Immediate,
        )
        .await?;
    Ok(())
}

async fn page_until_visible(
    pty: &PtySessionHandle,
    needle: &str,
    timeout_secs: u64,
    interval_ms: u64,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    while !pty.screen_text().contains(needle) && Instant::now() < deadline {
        pty.write(PAGE_UP)?;
        settle(interval_ms).await;
    }
    if pty.screen_text().contains(needle) {
        return Ok(());
    }
    anyhow::bail!(
        "paging never revealed {needle:?}; screen:\n{}",
        pty.screen_text()
    );
}

#[tokio::test]
async fn history_page_boundaries() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    for count in [255i64, 256, 257, 513] {
        seed_history_boundary(&world.data_dir, &cwd, count).await?;
        let pty = spawn_tui(&world, &["--continue"])?;
        wait_output(&pty, &format!("boundary-{count}"), 6).await?;
        exit_tui(&pty).await?;
        let outcome = pty.wait_exit(10).await?;
        assert!(
            outcome.status.success(),
            "history boundary {count} exited with {:?}",
            outcome.status
        );
        let out = plain_text(&outcome.output);
        assert!(
            out.contains(&format!("boundary-{count}")),
            "history boundary {count} missing tail: {}",
            tail_slice(&out, 600)
        );
        assert!(
            !out.contains("History refresh failed"),
            "history boundary {count} refresh error: {}",
            tail_slice(&out, 600)
        );
    }
    Ok(())
}

#[tokio::test]
async fn history_replacement_deletion_and_live_decision() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = resume_scenario(&world);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Permission(PermissionStep {
                id: "pty-permission".into(),
                title: "live approval survives paging".into(),
                ..PermissionStep::default()
            }),
            finish(),
        ],
    }];
    world.seed_fake_harness("main", &scenario);
    let cwd = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &cwd, 13, false, false).await?;
    mutate_history_replacement(&world.data_dir).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "replacement survived tool", 8).await?;
    for stale in [
        "outdated replacement source",
        "deleted message marker",
        "temporary tool",
    ] {
        let screen = pty.screen_text();
        assert!(
            !screen.contains(stale),
            "{stale} visible on screen:\n{screen}"
        );
        let output = plain_output(&pty);
        assert!(!output.contains(stale), "{stale} painted in output stream");
    }
    pty.write_str("approval keep\r")?;
    wait_screen(&pty, "live approval survives paging", 6).await?;
    page_until_visible(&pty, "answer-0", 10, 100).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("live approval survives paging"),
        "live decision lost after paging:\n{screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "replacement/decision history exited with {:?}",
        outcome.status
    );
    Ok(())
}

#[tokio::test]
async fn lazy_launch_and_failed_draft() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    let pty = spawn_tui(&world, &[])?;
    settle(800).await;
    assert!(
        !world.pid_file.exists(),
        "harness process started before the first prompt"
    );
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("lazy launch draft\r")?;
    wait_output(&pty, "echo(model-alpha): lazy launch draft", 6).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "lazy launch TUI exited with {:?}",
        outcome.status
    );
    assert!(
        world.pid_file.exists(),
        "first prompt did not launch the harness process"
    );
    let compact: String = plain_text(&outcome.output).split_whitespace().collect();
    assert!(
        compact.contains("echo(model-alpha):lazylaunchdraft"),
        "deferred prompt was not sent"
    );

    let fail_world = AcpcWorld::new();
    acpc_e2e::seed_harness(
        &fail_world.data_dir,
        "missing",
        &fail_world.path("definitely-missing-agent"),
        &[],
        &[],
        true,
    )?;
    let failed = spawn_tui(&fail_world, &[])?;
    settle(800).await;
    wait_screen(&failed, "Type a message", 10).await?;
    failed.write_str("keep this draft\r")?;
    wait_output(&failed, "Launch failed", 6).await?;
    let screen = failed.screen_text();
    assert!(
        screen.contains("keep this draft"),
        "failed launch did not preserve draft on screen:\n{screen}"
    );
    exit_tui(&failed).await?;
    let outcome = failed.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "failed launch TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("Launch failed"),
        "missing launch failure notice"
    );
    let compact: String = out.split_whitespace().collect();
    assert!(
        compact.contains("keepthisdraft"),
        "failed launch did not preserve draft"
    );
    Ok(())
}

#[tokio::test]
async fn large_history_paging_and_checkpoint() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &cwd, 13, true, false).await?;

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12", 20).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "large history open exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "latest marker missing from 10000-row history"
    );
    assert!(
        !out.contains("answer-0"),
        "oldest turn unexpectedly included in latest page"
    );

    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT head, state_json, facts_json, checksum FROM session_history_checkpoints LIMIT 1",
            (),
        )
        .await?;
    let original_checksum = {
        let row = rows
            .next()
            .await?
            .ok_or_else(|| anyhow::anyhow!("opening latest history did not create a checkpoint"))?;
        row.get::<String>(3)?
    };
    drop(rows);
    connection
        .execute(
            "UPDATE session_history_checkpoints SET checksum = 'corrupted'",
            (),
        )
        .await?;
    drop(connection);

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12", 20).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mutated checkpoint open exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "mutated checkpoint prevented correct rebuild"
    );
    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT checksum FROM session_history_checkpoints LIMIT 1",
            (),
        )
        .await?;
    let repaired = rows
        .next()
        .await?
        .ok_or_else(|| anyhow::anyhow!("checkpoint row missing after rebuild"))?
        .get::<String>(0)?;
    assert_ne!(repaired, "corrupted", "mutated checkpoint was not rebuilt");
    assert_eq!(
        repaired, original_checksum,
        "rebuilt checkpoint changed unexpectedly"
    );
    drop(rows);
    drop(connection);

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer-12", 15).await?;
    let screen = pty.screen_text();
    assert!(
        !screen.contains("answer-0"),
        "older turn visible before paging"
    );
    page_until_visible(&pty, "answer-0", 15, 80).await?;
    let final_screen = pty.screen_text();
    assert!(
        final_screen.contains("answer-0"),
        "older page did not load:\n{final_screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "older history paging exited with {:?}",
        outcome.status
    );
    assert!(
        final_screen.contains("answer-0"),
        "older page did not load: {final_screen}"
    );
    Ok(())
}

#[tokio::test]
async fn offline_history_hides_stale_approval() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &cwd, 13, false, true).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_output(&pty, "answer-12", 6).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "stale approval history exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("answer-12"),
        "history missing in stale approval check"
    );
    assert!(
        !out.contains("stale approval must not be actionable"),
        "offline history surfaced a stale approval"
    );
    Ok(())
}

#[tokio::test]
async fn history_commit_failure() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER aborting_agent_update BEFORE INSERT ON session_events \
             WHEN NEW.kind = 'agent_update' BEGIN SELECT RAISE(ABORT, 'forced history failure'); END",
            (),
        )
        .await?;
    drop(connection);

    let pty = spawn_tui(&world, &[])?;
    settle(800).await;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("trigger write failure\r")?;
    let deadline = Instant::now() + Duration::from_secs(15);
    loop {
        let output = plain_output(&pty);
        if output.contains("forced history failure") || output.contains("Session driver stopped") {
            break;
        }
        if Instant::now() >= deadline {
            let tail = plain_output(&pty);
            anyhow::bail!(
                "commit failure was not surfaced; screen:\n{}\noutput tail:\n{}",
                pty.screen_text(),
                tail_slice(&tail, 2000)
            );
        }
        settle(100).await;
    }
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "commit failure TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("forced history failure") || out.contains("Session driver stopped"),
        "commit failure was not surfaced"
    );
    Ok(())
}
