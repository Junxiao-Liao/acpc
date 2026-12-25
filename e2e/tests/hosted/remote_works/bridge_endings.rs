use acpc_e2e::hosted_support::HostedHost;
use acpc_e2e::hosted_support::bridge::BridgeIncoming;

use super::support::*;

async fn register(host: &HostedHost, token: &str) -> anyhow::Result<(BridgeSocket, Uuid)> {
    let id = Uuid::new_v4();
    let mut bridge = BridgeSocket::connect(host, token).await?;
    bridge
        .send_json(&json!({
            "type":"register",
            "id":id,
            "title":"Bridged work",
            "harness":"local",
            "cwd":"/work",
        }))
        .await?;
    let registered = bridge.next_message().await?;
    ensure!(registered["type"] == "registered", "{registered}");
    Ok((bridge, id))
}

async fn messages_until_closed(bridge: &mut BridgeSocket) -> anyhow::Result<Vec<Value>> {
    let mut messages = Vec::new();
    while let BridgeIncoming::Message(message) = bridge.next_incoming().await? {
        messages.push(message);
    }
    Ok(messages)
}

#[tokio::test]
async fn only_a_removed_work_tells_its_bridge_to_stop() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut removed, removed_id) = register(&host, &token).await?;
    let (mut kept, _) = register(&host, &token).await?;

    let (status, body) = host
        .api_json(
            Method::DELETE,
            &format!("/api/works/{removed_id}"),
            &token,
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{body}");
    assert_eq!(
        messages_until_closed(&mut removed).await?,
        [json!({"type":"close"})]
    );

    let stopped = host.interrupt().await?;
    assert!(stopped.success(), "{}", stopped.stderr);
    assert_eq!(
        messages_until_closed(&mut kept).await?,
        Vec::<Value>::new(),
        "a stopping host must not end the bridge for good"
    );
    Ok(())
}
