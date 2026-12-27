use acpc_e2e::hosted_support::{EMAIL, HostedFixture, HostedHost, SECOND_EMAIL, native_auth};

use super::hosted_bridge_push_and_projects::{
    agent_update_event, snapshot_at_head, spawn_post, work_event,
};
use super::support::*;

const SESSIONS: usize = 20;

async fn register(
    host: &HostedHost,
    token: &str,
    id: Uuid,
    rest: Value,
) -> anyhow::Result<BridgeSocket> {
    let mut bridge = BridgeSocket::connect(host, token).await?;
    let mut registration = json!({
        "type":"register","id":id,"title":"","harness":"local","cwd":"/work",
    });
    if let (Some(all), Some(rest)) = (registration.as_object_mut(), rest.as_object()) {
        all.extend(rest.clone());
    }
    bridge.send_json(&registration).await?;
    Ok(bridge)
}

async fn works(host: &HostedHost, token: &str) -> anyhow::Result<Vec<Value>> {
    let (status, works) = host
        .api_json(Method::GET, "/api/works", token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{works}");
    Ok(works.as_array().cloned().unwrap_or_default())
}

#[tokio::test]
async fn any_number_of_sessions_can_be_shared() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    for _ in 0..SESSIONS {
        let (bridge, _) = register_bridge(&host, &token).await?;
        drop(bridge);
    }
    assert_eq!(works(&host, &token).await?.len(), SESSIONS);
    Ok(())
}

#[tokio::test]
async fn long_names_end_with_a_mark() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let folder = format!("/{}", "deep/".repeat(200));
    let id = Uuid::new_v4();
    let names = json!({"title":"t".repeat(1200),"cwd":folder});
    let mut bridge = register(&host, &token, id, names).await?;
    assert_eq!(bridge.next_message().await?["type"], "registered");
    let listed = works(&host, &token).await?;
    assert_eq!(listed[0]["cwd"], folder);
    assert_eq!(listed[0]["title"], format!("{}…", "t".repeat(1000)));
    Ok(())
}

#[tokio::test]
async fn a_refused_registration_says_why() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let mut fixture = HostedFixture::auth(root.path()).await?;
    let host = fixture.start().await?;
    let token = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let other = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let (_kept, id) = register_bridge(&host, &token).await?;
    for (rest, reason) in [
        (json!({}), "work identifier unavailable"),
        (
            json!({"cwd":7}),
            "the server cannot read what this version of acpc sends",
        ),
    ] {
        let mut refused = register(&host, &other, id, rest).await?;
        assert_eq!(refused.wait_closed().await?, reason);
    }
    Ok(())
}

#[tokio::test]
async fn a_call_ends_when_its_computer_goes_away() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, work) = register_bridge(&host, &token).await?;
    let path = format!("/api/works/{work}/switch");
    let waiting = spawn_post(&host, &token, &path, json!({"harness":"other"}));
    assert_eq!(bridge.next_message().await?["type"], "switch_harness");
    drop(bridge);
    let (status, reason) = timeout(Duration::from_secs(5), waiting).await???;
    assert_eq!(status, StatusCode::GONE, "{reason}");
    assert_eq!(reason, "remote work disconnected");
    Ok(())
}

#[tokio::test]
async fn an_event_of_a_newer_app_does_not_end_the_session() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, work) = register_bridge(&host, &token).await?;
    let newer = work_event(
        work,
        2,
        "invented_later",
        &json!({"detail":{"depth":[1, 2]}}),
    );
    bridge
        .send_json(&agent_update_event(work, 1, "before"))
        .await?;
    bridge.send_json(&newer).await?;
    bridge.send_json(&json!({"type":"invented_later"})).await?;
    bridge
        .send_json(&agent_update_event(work, 3, "after"))
        .await?;
    let snapshot = snapshot_at_head(&host, &token, work, 3).await?;
    assert_eq!(snapshot["events"][1], newer["event"]);
    assert_eq!(snapshot["events"][2]["update"]["content"]["text"], "after");
    assert_eq!(works(&host, &token).await?[0]["active"], true);
    Ok(())
}

fn question(work: Uuid, seq: i64, decision: Uuid) -> Value {
    work_event(
        work,
        seq,
        "permission_requested",
        &json!({"card":{
            "decision_id":decision,
            "title":"Run tests",
            "can_approve":true,
            "can_deny":true,
            "can_always_this_session":true,
        }}),
    )
}

fn withdrawal(work: Uuid, seq: i64, decision: Uuid) -> Value {
    work_event(
        work,
        seq,
        "permission_withdrawn",
        &json!({"decision_id":decision}),
    )
}

async fn send_all(bridge: &mut BridgeSocket, events: &[Value]) -> anyhow::Result<()> {
    for event in events {
        bridge.send_json(event).await?;
    }
    Ok(())
}

#[tokio::test]
async fn only_requests_that_still_wait_are_pushed() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let mut pushes = PushReceiver::start().await?;
    let mut fixture = VapidFixture::open(root.path()).await?;
    let host = fixture.start().await?;
    let token = native_auth(&host, &mut fixture.smtp, OWNER_EMAIL).await?;
    let subscription = json!({
        "endpoint":format!("http://127.0.0.1:{}/push",pushes.port),
        "keys":{"p256dh":TEST_P256_PUB_B64,"auth":TEST_AUTH_B64},
    });
    let subscribe = host.api_json(
        Method::POST,
        "/api/push/subscribe",
        &token,
        Some(&subscription),
    );
    assert_eq!(subscribe.await?.0, StatusCode::CREATED);

    let work = Uuid::new_v4();
    let decisions: [Uuid; 5] = std::array::from_fn(|_| Uuid::new_v4());
    let mut bridge = register(&host, &token, work, json!({"head":3})).await?;
    assert_eq!(bridge.next_message().await?["resume_seq"], 0);
    let history = [
        question(work, 1, decisions[0]),
        withdrawal(work, 2, decisions[0]),
        question(work, 3, decisions[1]),
        question(work, 4, decisions[2]),
    ];
    send_all(&mut bridge, &history).await?;
    snapshot_at_head(&host, &token, work, 4).await?;
    drop(bridge);

    let mut bridge = register(&host, &token, work, json!({})).await?;
    assert_eq!(bridge.next_message().await?["resume_seq"], 4);
    let missed = [
        question(work, 5, decisions[3]),
        withdrawal(work, 6, decisions[3]),
        question(work, 7, decisions[4]),
    ];
    send_all(&mut bridge, &missed).await?;
    let mut pushed = Vec::new();
    for _ in 0..3 {
        pushed.push(pushes.next_delivery().await?.topic);
    }
    pushed.sort_unstable();
    let mut expected = [1, 2, 4].map(|index: usize| decisions[index].simple().to_string());
    expected.sort_unstable();
    assert_eq!(pushed, expected);
    Ok(())
}
