use super::support::*;

pub async fn submit_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    text: &str,
    after_seq: i64,
) -> anyhow::Result<Value> {
    let (status, turn) = post_turn(
        host,
        TurnRequest {
            chat,
            token,
            text,
            after_seq,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::OK, "turn rejected: {status} {turn}");
    ensure!(turn.is_array(), "turn response was not an array");
    Ok(turn)
}

async fn assert_target_catalog_and_foreign_scope(
    host: &CloudHost,
    chat: &str,
    targets_path: &str,
    token: &str,
    foreign: &str,
    launches: &std::path::Path,
) -> anyhow::Result<()> {
    let (status, targets) = host
        .api_json(Method::GET, targets_path, token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {targets}");
    let target_items = targets
        .get("targets")
        .and_then(Value::as_array)
        .context("targets list missing")?;
    let mut harnesses = Vec::new();
    for item in target_items {
        harnesses.push(
            item.get("harness")
                .and_then(Value::as_str)
                .context("target harness missing")?,
        );
    }
    harnesses.sort_unstable();
    ensure!(harnesses == ["alpha", "beta"], "{targets}");
    ensure!(
        targets.get("harness") == Some(&json!("beta"))
            && targets.get("model") == Some(&json!("beta-deep"))
            && targets.get("source") == Some(&json!("project")),
        "{targets}"
    );
    let (status, response) = host
        .api_json(Method::GET, targets_path, foreign, None)
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let before = read_text_or_empty(launches);
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            foreign,
            Some(&json!({"harness":"alpha","model":"alpha-fast"})),
        )
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    ensure!(
        read_text_or_empty(launches) == before,
        "foreign switch probed the runtime"
    );
    Ok(())
}

async fn targets_with_efforts(
    host: &CloudHost,
    targets_path: &str,
    token: &str,
) -> anyhow::Result<Value> {
    let mut changes = host.open_sse("/api/cloud/catalog/changes", token).await?;
    loop {
        expect_sse_data(&mut changes, "catalog_changed", SSE_WINDOW).await?;
        let (status, targets) = host
            .api_json(Method::GET, targets_path, token, None)
            .await?;
        ensure!(status == StatusCode::OK, "{status} {targets}");
        if targets["effort_options"] != json!([]) {
            return Ok(targets);
        }
    }
}

async fn exercise_switch_and_effort(
    host: &CloudHost,
    chat: &str,
    targets_path: &str,
    token: &str,
    foreign: &str,
) -> anyhow::Result<()> {
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            token,
            Some(&json!({"harness":"beta","model":"missing"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {response}");
    let (status, targets_after) = host
        .api_json(Method::GET, targets_path, token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && targets_after.get("harness") == Some(&json!("beta"))
            && targets_after.get("model") == Some(&json!("beta-deep"))
            && targets_after.get("source") == Some(&json!("project")),
        "{status} {targets_after}"
    );
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/switch"),
            token,
            Some(&json!({"harness":"alpha","model":"alpha-fast"})),
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {response}");
    let targets_after = targets_with_efforts(host, targets_path, token).await?;
    ensure!(
        targets_after.get("harness") == Some(&json!("alpha"))
            && targets_after.get("model") == Some(&json!("alpha-fast"))
            && targets_after.get("source") == Some(&json!("chat")),
        "{targets_after}"
    );
    let effort_items = targets_after
        .get("effort_options")
        .and_then(Value::as_array)
        .context("effort options missing")?;
    let mut values = Vec::new();
    for item in effort_items {
        values.push(
            item.get("value")
                .and_then(Value::as_str)
                .context("effort value missing")?,
        );
    }
    ensure!(values == ["low", "medium", "high"], "{targets_after}");
    let (status, effort) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/effort"),
            token,
            Some(&json!({"thought_level":"high"})),
        )
        .await?;
    ensure!(
        status == StatusCode::OK && effort.get("thought_level") == Some(&json!("high")),
        "{status} {effort}"
    );
    let (status, response) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/effort"),
            foreign,
            Some(&json!({"thought_level":"high"})),
        )
        .await?;
    ensure!(status == StatusCode::NOT_FOUND, "{status} {response}");
    let (status, targets_effort) = host
        .api_json(Method::GET, targets_path, token, None)
        .await?;
    ensure!(
        status == StatusCode::OK && targets_effort.get("effort") == Some(&json!("high")),
        "{status} {targets_effort}"
    );
    Ok(())
}

async fn assert_tool_heavy_turn(
    host: &CloudHost,
    chat: &str,
    token: &str,
    head: i64,
    runtime_dir: &std::path::Path,
) -> anyhow::Result<Value> {
    let turn = submit_turn(host, chat, token, "tool heavy", head).await?;
    let events = turn.as_array().context("turn is not an array")?;
    let tool_updates: Vec<&Value> = events
        .iter()
        .filter_map(|event| event.get("update"))
        .filter(|update| update.get("sessionUpdate") == Some(&json!("tool_call")))
        .collect();
    ensure!(tool_updates.len() == 20, "{tool_updates:?}");
    let ids: BTreeSet<&str> = tool_updates
        .iter()
        .filter_map(|update| update.get("toolCallId").and_then(Value::as_str))
        .collect();
    ensure!(ids.len() == 20, "{tool_updates:?}");
    ensure!(
        tool_updates
            .iter()
            .all(|update| update.get("status") == Some(&json!("completed"))),
        "{tool_updates:?}"
    );
    ensure!(events.len() == 23, "{turn}");
    ensure!(
        answer_text(&turn)?.starts_with("answer:sha256:01010:alpha-fast:tool heavy:h2"),
        "{}",
        answer_text(&turn)?
    );
    let entries = read_jsonl(&runtime_dir.join("prompts.jsonl"))?;
    let writes: Vec<&Value> = entries
        .iter()
        .filter(|entry| {
            entry.get("config_write").and_then(|write| write.get("id"))
                == Some(&json!("thought_level"))
        })
        .collect();
    ensure!(
        writes.iter().any(|entry| {
            entry
                .get("config_write")
                .and_then(|write| write.get("value"))
                == Some(&json!("high"))
        }),
        "{entries:?}"
    );
    Ok(turn)
}

async fn assert_history_window(
    host: &CloudHost,
    chat: &str,
    token: &str,
    head: i64,
    turn: &Value,
) -> anyhow::Result<()> {
    let (status, history) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history"),
            token,
            None,
        )
        .await?;
    ensure!(status == StatusCode::OK, "{status} {history}");
    let expected_head = head + turn_len(turn);
    ensure!(
        history.get("version") == Some(&json!(1))
            && history.get("logical_session_id") == Some(&json!(chat))
            && history.get("head") == Some(&json!(expected_head))
            && history.get("before").is_some_and(Value::is_null),
        "{history}"
    );
    let floor = history
        .get("floor")
        .and_then(Value::as_i64)
        .context("history floor missing")?;
    ensure!(floor <= expected_head, "{history}");
    let history_events = history
        .get("events")
        .and_then(Value::as_array)
        .context("history events missing")?;
    let mut seqs = Vec::new();
    for item in history_events {
        seqs.push(
            item.get("seq")
                .and_then(Value::as_i64)
                .context("history event seq missing")?,
        );
    }
    ensure!(
        seqs == (floor..=expected_head).collect::<Vec<_>>(),
        "history seqs {seqs:?}, floor {floor}, head {expected_head}"
    );
    let (status, older) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history?before={floor}"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && older.get("before") == Some(&json!(floor))
            && older.get("head") == Some(&json!(floor - 1)),
        "{status} {older}"
    );
    Ok(())
}

#[tokio::test]
async fn cloud_targets_turns_and_history() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let project = create_project(
        host,
        &token,
        json!({"title":"mock project","instructions":"be exact","default_harness":"beta","default_model":"beta-deep"}),
    )
    .await?;
    let chat = create_chat(
        host,
        &token,
        json!({"title":"mock chat","project_id":id_text(&project)?}),
    )
    .await?;
    let chat = id_text(&chat)?;
    let targets_path = format!("/api/cloud/chats/{chat}/targets");
    let foreign = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let launches = boot.runtime_dir.join("launches.txt");
    assert_target_catalog_and_foreign_scope(
        host,
        &chat,
        &targets_path,
        &token,
        &foreign,
        &launches,
    )
    .await?;
    let first = submit_turn(host, &chat, &token, "first question", 0).await?;
    ensure!(
        answer_text(&first)?.starts_with("answer:sha256:02020:beta-deep:first question:h0"),
        "{}",
        answer_text(&first)?
    );
    let (status, stale) = post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token: &token,
            text: "stale",
            after_seq: 0,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(
        status == StatusCode::CONFLICT && stale == json!("cloud chat cursor changed"),
        "{status} {stale}"
    );
    exercise_switch_and_effort(host, &chat, &targets_path, &token, &foreign).await?;
    let head = current_head(host, &chat, &token).await?;
    let turn = assert_tool_heavy_turn(host, &chat, &token, head, &boot.runtime_dir).await?;
    assert_history_window(host, &chat, &token, head, &turn).await?;
    Ok(())
}
