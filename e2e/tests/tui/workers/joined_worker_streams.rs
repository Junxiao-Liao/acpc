use super::support::COMPOSER;
use crate::history::support::*;
use acpc_e2e::tui_support::send_and_wait_for_the_end;

const WORDS: usize = 400;
const PREVIEWS: usize = 200;

fn from(session: &str, update: &Value) -> Value {
    json!({"kind": "orchestration_update", "session_id": session, "update": update})
}

fn piece(worker: &str, index: usize) -> Value {
    from(
        worker,
        &json!({
            "sessionUpdate": "agent_message_chunk",
            "messageId": "long-message",
            "content": {"type": "text", "text": format!("{worker}-{index}. ")},
        }),
    )
}

fn preview(worker: &str, index: usize) -> Value {
    from(
        worker,
        &json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "long-command",
            "status": "in_progress",
            "content": [{"type": "content", "content": {"type": "text", "text": format!("line {index}")}}],
        }),
    )
}

fn snapshot(session: &str, worker: &str, number: usize, state: &Value) -> Value {
    from(
        session,
        &json!({"sessionUpdate": "subagent_update", "sessionId": worker, "title": worker, "spawn_seq": number, "state": state}),
    )
}

fn events_of_two_workers(session: &str, cwd: &str) -> Vec<Value> {
    let workers = ["alpha", "beta"];
    let of_both = |count: usize, event: fn(&str, usize) -> Value| {
        (0..count).flat_map(move |index| workers.map(|worker| event(worker, index)))
    };
    let turn_id = Uuid::new_v4().to_string();
    let tool = json!({"sessionUpdate": "tool_call", "toolCallId": "long-command", "title": "long command", "status": "in_progress"});
    let mut events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
        json!({"kind": "prompt_submitted", "text": "ask both", "turn_id": turn_id}),
    ];
    let running = json!({"state": "running"});
    events.extend(
        (1..)
            .zip(workers)
            .map(|(number, worker)| snapshot(session, worker, number, &running)),
    );
    events.extend(workers.map(|worker| from(worker, &tool)));
    events.extend(of_both(PREVIEWS, preview));
    events.push(json!({"kind": "prompt_finished", "turn_id": turn_id}));
    events.extend(of_both(WORDS, piece));
    events
}

fn text_of(events: &[Value], worker: &str) -> String {
    events
        .iter()
        .filter(|event| event["session_id"] == worker)
        .filter(|event| event["update"]["sessionUpdate"] == "agent_message_chunk")
        .filter_map(|event| event["update"]["content"]["text"].as_str())
        .collect()
}

#[tokio::test]
async fn worker_streams_of_an_old_session_are_joined_when_it_is_opened() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = resume_scenario(&world);
    scenario.prompts = echo_scenario(&world).prompts;
    world.seed_fake_harness("main", &scenario);
    let cwd = canonical_workspace(&world);
    let session = Uuid::new_v4();
    let stored = events_of_two_workers(&session.to_string(), &cwd);
    let count = stored.len();
    insert_seed(
        &world.data_dir,
        &session.to_string(),
        &cwd,
        now_ms(),
        stored.clone(),
    )
    .await?;

    let store = acpc_e2e::db_fixtures::open_store(&world.data_dir).await?;
    let page = store.history_page(session, None).await?;
    drop(store);
    assert_eq!((page.floor, page.head), (1, count as i64));
    assert!(
        page.events.len() < 20,
        "{} of {count} events were read",
        page.events.len()
    );
    let read = page
        .events
        .iter()
        .map(serde_json::to_value)
        .collect::<Result<Vec<_>, _>>()?;
    for worker in ["alpha", "beta"] {
        assert_eq!(text_of(&read, worker), text_of(&stored, worker));
        let last = read.iter().rfind(|event| {
            event["session_id"] == worker && event["update"]["sessionUpdate"] == "tool_call_update"
        });
        assert_eq!(
            last.map(|event| &event["update"]["content"][0]["content"]["text"]),
            Some(&json!(format!("line {}", PREVIEWS - 1))),
            "the last preview of {worker} is lost: {read:?}"
        );
    }

    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "Worker · beta", 10).await?;
    wait_screen(&pty, COMPOSER, 10).await?;
    send_and_wait_for_the_end(&pty, "still here", "echo(model-alpha): still here").await?;
    pty.write(ALT_WORKERS)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "acpc › Worker · alpha", 5).await?;
    pty.write(END)?;
    wait_screen(&pty, &format!("alpha-{}.", WORDS - 1), 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "▸ Workers", 5).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
