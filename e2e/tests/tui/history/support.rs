pub use acpc_e2e::acpc_world::AcpcWorld;
pub use acpc_e2e::fake_acp_spec::{
    AttachScript, PermissionStep, PromptScript, Scenario, Step, finish, text,
};
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    CTRL_C, END, ENTER, ESC, assert_screen, assert_screen_absent, exit_tui, focus_row_down,
    mouse_click, plain_output, plain_text, settle, wait_screen, wait_screen_clear,
};
pub use serde_json::{Value, json};
pub use std::path::Path;
pub use std::time::{Duration, Instant};
pub use uuid::Uuid;
pub const ALT_WORKERS: &[u8] = b"\x1bw";
pub const PAGE_UP: &[u8] = b"\x1b[5~";
pub const PAGE_DOWN: &[u8] = b"\x1b[6~";
pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis() as i64)
}
pub fn canonical_workspace(world: &AcpcWorld) -> String {
    dunce::canonicalize(&world.workspace)
        .unwrap_or_else(|_| world.workspace.clone())
        .display()
        .to_string()
}
pub fn resume_scenario(world: &AcpcWorld) -> Scenario {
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
pub fn echo_scenario(world: &AcpcWorld) -> Scenario {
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
pub fn spawn_tui(world: &AcpcWorld, extra_args: &[&str]) -> anyhow::Result<PtySessionHandle> {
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
pub fn tail_slice(text: &str, len: usize) -> &str {
    let mut start = text.len().saturating_sub(len);
    while start < text.len() && !text.is_char_boundary(start) {
        start += 1;
    }
    &text[start..]
}
pub async fn wait_output(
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
pub fn agent_update(update: &Value) -> Value {
    json!({"kind": "agent_update", "update": update})
}
pub async fn insert_seed(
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
        let mut params: Vec<rusqlite::types::Value> = Vec::with_capacity(chunk.len() * 4);
        for (seq, kind, serialized) in chunk {
            params.push(rusqlite::types::Value::Text(session_id.to_owned()));
            params.push(rusqlite::types::Value::Integer(*seq));
            params.push(rusqlite::types::Value::Text(kind.clone()));
            params.push(rusqlite::types::Value::Text(serialized.clone()));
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
            return Err(error);
        }
    }
    Ok(())
}
pub async fn seed_turn_history(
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
                &json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}}),
            ));
        }
        events.push(agent_update(
            &json!({"sessionUpdate": "agent_message", "content": {"type": "text", "text": format!("answer-{turn}")}}),
        ));
        events.push(json!({"kind": "prompt_finished", "turn_id": turn_id}));
    }
    insert_seed(data_dir, &session_id, cwd, now_ms(), events).await
}
pub async fn page_until_visible(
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

pub fn ends_before_opening(after_ms: u64, code: i32) -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.startup = vec![Step::Delay { ms: after_ms }, Step::Exit { code }];
    scenario
}
