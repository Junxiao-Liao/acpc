use super::cloud_projects::{
    assert_project_chat_refuses_switch_without_runtime, assert_project_file_round_trip,
    create_project_with_defaults,
};
use super::support::*;
use acpc_e2e::hosted_support::HostedHost;

pub async fn verify_hosted_bridge_push_and_projects() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let mut pushes = PushReceiver::start().await?;
    let mut fixture = VapidFixture::open(root.path()).await?;
    let host = fixture.start().await?;

    let token =
        acpc_e2e::hosted_support::native_auth(&host, &mut fixture.smtp, OWNER_EMAIL).await?;

    let vapid = authed(&host, &token, "GET", "/api/push/vapid-key", None).await?;
    ensure!(
        vapid.status == StatusCode::OK
            && vapid.body == Some(json!({"public_key":TEST_P256_PUB_B64})),
        "unexpected vapid key response: {} {:?}",
        vapid.status,
        vapid.body
    );

    let subscribe = authed(
        &host,
        &token,
        "POST",
        "/api/push/subscribe",
        Some(&json!({
            "endpoint":format!("http://127.0.0.1:{}/push",pushes.port),
            "keys":{"p256dh":TEST_P256_PUB_B64,"auth":TEST_AUTH_B64},
        })),
    )
    .await?;
    ensure!(
        subscribe.status == StatusCode::CREATED,
        "push subscribe rejected with {}",
        subscribe.status
    );

    let pid = create_project_with_defaults(&host, &token).await?;
    assert_project_file_round_trip(&host, &token, &pid).await?;
    assert_project_chat_refuses_switch_without_runtime(&host, &token, &pid).await?;
    run_bridge_scenario(&host, &token, &mut pushes).await
}

pub async fn authed(
    host: &HostedHost,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> anyhow::Result<acpc_e2e::hosted_support::RawResponse> {
    let bearer = format!("Bearer {token}");
    host.raw_request(method, path, &[("Authorization", bearer.as_str())], body)
        .await
}

pub async fn snapshot_at_head(
    host: &HostedHost,
    token: &str,
    work_id: Uuid,
    expected_head: i64,
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + DEADLINE;
    let mut latest = None;
    while Instant::now() < deadline {
        let (status, snapshot) = host
            .api_json(
                Method::GET,
                &format!("/api/works/{work_id}/snapshot"),
                token,
                None,
            )
            .await?;
        latest = Some((status, snapshot.clone()));
        if status == StatusCode::OK && snapshot["head"] == expected_head {
            return Ok(snapshot);
        }
        sleep(Duration::from_millis(50)).await;
    }
    anyhow::bail!("snapshot did not reach {expected_head}: {latest:?}")
}

pub fn work_event(work_id: Uuid, seq: i64, kind: &str, rest: &Value) -> Value {
    let mut event = json!({
        "logical_session_id":work_id,
        "seq":seq,
        "kind":kind,
    });
    if let (Some(target), Some(extra)) = (event.as_object_mut(), rest.as_object()) {
        for (key, value) in extra {
            target.insert(key.clone(), value.clone());
        }
    }
    json!({"type":"event","event":event})
}

pub fn agent_update_event(work_id: Uuid, seq: i64, text: &str) -> Value {
    work_event(
        work_id,
        seq,
        "agent_update",
        &json!({"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}}),
    )
}

async fn register_bridged_work(
    host: &HostedHost,
    token: &str,
    bridge: &mut BridgeSocket,
    work_id: Uuid,
) -> anyhow::Result<()> {
    bridge
        .send_json(&json!({
            "type":"register",
            "id":work_id,
            "title":"Local TUI Demo",
            "harness":"demo",
            "cwd":"/work/demo",
            "controls":{
                "models":[{"id":"model-alpha","name":"Alpha"}],
                "current_model":"model-alpha",
                "commands":[{"name":"research"}],
            },
        }))
        .await?;
    let ack = bridge.next_message().await?;
    ensure!(
        ack["type"] == "registered" && ack["work_id"] == json!(work_id),
        "unexpected bridge ack: {ack}"
    );

    let (status, works) = host
        .api_json(Method::GET, "/api/works", token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && works.as_array().is_some_and(|rows| rows.len() == 1)
            && works[0]["id"] == json!(work_id),
        "unexpected works list: {status} {works}"
    );

    let (status, chats) = host
        .api_json(Method::GET, "/api/cloud/chats", token, None)
        .await?;
    ensure!(
        status == StatusCode::OK
            && chats
                .as_array()
                .is_some_and(|rows| rows.iter().all(|chat| chat["id"] != json!(work_id))),
        "bridged work leaked into cloud chats: {status} {chats}"
    );

    Ok(())
}

async fn assert_permission_is_pushed(
    bridge: &mut BridgeSocket,
    pushes: &mut PushReceiver,
    work_id: Uuid,
    perm_id: Uuid,
) -> anyhow::Result<()> {
    bridge
        .send_json(&work_event(
            work_id,
            1,
            "permission_requested",
            &json!({"card":{
                "decision_id":perm_id,
                "title":"Run tests",
                "can_approve":true,
                "can_deny":true,
                "can_always_this_session":true,
            }}),
        ))
        .await?;

    let push = pushes.next_delivery().await?;
    ensure!(
        push.encoding == "aes128gcm",
        "unexpected push encoding: {push:?}"
    );
    ensure!(
        push.authorization.starts_with("vapid t=")
            && push.authorization.contains(TEST_P256_PUB_B64),
        "unexpected push authorization: {push:?}"
    );
    ensure!(push.body_len > 86, "push body too small: {push:?}");
    ensure!(
        push.ttl == "86400" && push.topic == perm_id.simple().to_string(),
        "a sleeping phone would lose the push: {push:?}"
    );

    Ok(())
}

async fn assert_commands_reach_bridge(
    host: &HostedHost,
    token: &str,
    bridge: &mut BridgeSocket,
    work_id: Uuid,
    perm_id: Uuid,
) -> anyhow::Result<()> {
    let mut prompt_received = false;
    let mut perm_received = false;

    let prompt_post = spawn_post(
        host,
        token,
        &format!("/api/works/{work_id}/prompts"),
        json!({"text":"check bridge"}),
    );
    let first = bridge.next_message().await?;
    handle_command(bridge, &first, &mut prompt_received, &mut perm_received).await?;
    let (status, reply) = prompt_post.await??;
    ensure!(
        status == StatusCode::ACCEPTED && reply.get("turn_id").is_some(),
        "unexpected prompt reply: {status} {reply}"
    );

    let perm_post = spawn_post(
        host,
        token,
        &format!("/api/works/{work_id}/permissions/{perm_id}"),
        json!({"decision":"approve"}),
    );
    let second = bridge.next_message().await?;
    handle_command(bridge, &second, &mut prompt_received, &mut perm_received).await?;
    let (status, perm_reply) = perm_post.await??;
    ensure!(
        status == StatusCode::OK && perm_reply["status"] == "resolved",
        "unexpected permission reply: {status} {perm_reply}"
    );
    ensure!(
        prompt_received && perm_received,
        "bridge did not receive both commands: prompt={prompt_received} perm={perm_received}"
    );

    Ok(())
}

fn assert_snapshot_window(snapshot: &Value, work_id: Uuid) -> anyhow::Result<()> {
    ensure!(
        snapshot["version"] == 1 && snapshot["logical_session_id"] == json!(work_id),
        "unexpected snapshot header: {snapshot}"
    );
    ensure!(
        snapshot["floor"] == 2
            && snapshot["oldest"] == 1
            && snapshot["events"]
                .as_array()
                .is_some_and(|rows| rows.len() == 1000),
        "unexpected snapshot window: floor={} len={}",
        snapshot["floor"],
        snapshot["events"].as_array().map_or(0, Vec::len)
    );
    let rows = snapshot["events"]
        .as_array()
        .context("missing snapshot events")?;
    let first_seqs: Vec<i64> = rows
        .iter()
        .take(3)
        .filter_map(|row| row["seq"].as_i64())
        .collect();
    assert_eq!(first_seqs, [2, 3, 4]);
    let last_seqs: Vec<i64> = rows
        .iter()
        .rev()
        .take(3)
        .filter_map(|row| row["seq"].as_i64())
        .collect();
    assert_eq!(last_seqs, [1001, 1000, 999]);
    let floor = snapshot["floor"]
        .as_i64()
        .context("missing snapshot floor")?;
    ensure!(
        rows.iter()
            .enumerate()
            .all(|(index, row)| row["seq"].as_i64() == Some(floor + index as i64)),
        "snapshot events are not contiguous from floor"
    );
    let state = snapshot["state"]
        .as_array()
        .context("missing snapshot state")?;
    let state_seqs: Vec<i64> = state.iter().filter_map(|row| row["seq"].as_i64()).collect();
    ensure!(state_seqs == [1], "unexpected snapshot state: {state:?}");
    ensure!(
        state[0]["kind"] == "permission_requested",
        "unexpected snapshot state head: {}",
        state[0]
    );

    Ok(())
}

async fn assert_duplicate_event_is_ignored(
    host: &HostedHost,
    token: &str,
    bridge: &mut BridgeSocket,
    work_id: Uuid,
) -> anyhow::Result<()> {
    bridge
        .send_json(&work_event(
            work_id,
            1001,
            "agent_update",
            &json!({"update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"duplicate"}}}),
        ))
        .await?;
    sleep(Duration::from_millis(250)).await;
    let snapshot = snapshot_at_head(host, token, work_id, 1001).await?;
    ensure!(
        !snapshot["events"]
            .as_array()
            .is_some_and(|rows| rows.iter().any(|row| {
                row["seq"] == 1001
                    && serde_json::to_string(row).is_ok_and(|text| text.contains("duplicate"))
            })),
        "duplicate sequence entered the snapshot"
    );

    bridge
        .send_json(&agent_update_event(work_id, 1002, "after duplicate"))
        .await?;
    let snapshot = snapshot_at_head(host, token, work_id, 1002).await?;
    ensure!(
        snapshot["floor"] == 3
            && snapshot["events"]
                .as_array()
                .and_then(|rows| rows.last())
                .is_some_and(|row| row["seq"] == 1002),
        "unexpected snapshot after head advance: floor={}",
        snapshot["floor"]
    );

    Ok(())
}

async fn assert_event_tail(host: &HostedHost, token: &str, work_id: Uuid) -> anyhow::Result<()> {
    let (status, tail) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=1001"),
            token,
            None,
        )
        .await?;
    let tail_seqs: Option<Vec<i64>> = tail
        .as_array()
        .map(|rows| rows.iter().filter_map(|row| row["seq"].as_i64()).collect());
    ensure!(
        status == StatusCode::OK && tail_seqs == Some(vec![1002]),
        "unexpected events tail: {status} {tail}"
    );
    let (status, empty) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=1002"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK && empty == json!([]),
        "unexpected events end: {status} {empty}"
    );

    Ok(())
}

pub async fn run_bridge_scenario(
    host: &HostedHost,
    token: &str,
    pushes: &mut PushReceiver,
) -> anyhow::Result<()> {
    let work_id = Uuid::new_v4();
    let perm_id = Uuid::new_v4();
    let mut bridge = BridgeSocket::connect(host, token).await?;

    register_bridged_work(host, token, &mut bridge, work_id).await?;
    assert_permission_is_pushed(&mut bridge, pushes, work_id, perm_id).await?;
    assert_commands_reach_bridge(host, token, &mut bridge, work_id, perm_id).await?;
    let (status, events) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=0"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && events.as_array().is_some_and(|rows| rows.len() == 1)
            && events[0]["seq"] == 1,
        "unexpected events: {status} {events}"
    );

    for seq in 2..1002 {
        bridge
            .send_json(&work_event(
                work_id,
                seq,
                "agent_update",
                &json!({"update":{
                    "sessionUpdate":"agent_message_chunk",
                    "messageId":"long-tail",
                    "content":{"type":"text","text":format!("event {seq}")},
                }}),
            ))
            .await?;
    }

    let snapshot = snapshot_at_head(host, token, work_id, 1001).await?;
    assert_snapshot_window(&snapshot, work_id)?;
    assert_duplicate_event_is_ignored(host, token, &mut bridge, work_id).await?;
    assert_event_tail(host, token, work_id).await?;
    bridge
        .send_json(&agent_update_event(work_id, 1004, "gap"))
        .await?;
    bridge.wait_closed().await?;
    let (status, after_gap) = host
        .api_json(
            Method::GET,
            &format!("/api/works/{work_id}/events?after_seq=1002"),
            token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK || status == StatusCode::NOT_FOUND,
        "unexpected post-gap events status: {status} {after_gap}"
    );
    if status == StatusCode::OK {
        ensure!(
            after_gap == json!([]),
            "unexpected post-gap events: {after_gap}"
        );
    }
    Ok(())
}

pub async fn handle_command(
    bridge: &mut BridgeSocket,
    message: &Value,
    prompt_received: &mut bool,
    perm_received: &mut bool,
) -> anyhow::Result<()> {
    match message["type"].as_str() {
        Some("submit_prompt") => {
            *prompt_received = true;
            let request_id = message["request_id"].clone();
            bridge
                .send_json(&json!({
                    "type":"response",
                    "request_id":request_id,
                    "ok":true,
                    "payload":{"turn_id":Uuid::new_v4()},
                }))
                .await?;
        }
        Some("resolve_permission") => {
            *perm_received = true;
            let request_id = message["request_id"].clone();
            bridge
                .send_json(&json!({
                    "type":"response",
                    "request_id":request_id,
                    "ok":true,
                    "payload":{"status":"resolved"},
                }))
                .await?;
        }
        _ => {}
    }
    Ok(())
}

pub fn spawn_post(
    host: &HostedHost,
    token: &str,
    path: &str,
    body: Value,
) -> tokio::task::JoinHandle<anyhow::Result<(StatusCode, Value)>> {
    let client = host.client.clone();
    let url = host.url(path);
    let token = token.to_owned();
    tokio::spawn(async move {
        let response = client
            .post(url)
            .bearer_auth(token)
            .json(&body)
            .timeout(DEADLINE)
            .send()
            .await?;
        let status = response.status();
        let text = response.text().await?;
        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        Ok((status, value))
    })
}

#[tokio::test]
async fn hosted_bridge_push_and_projects() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    timeout(CASE_TWO_BUDGET, verify_hosted_bridge_push_and_projects()).await??;
    Ok(())
}
