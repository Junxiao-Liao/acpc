use acpc_e2e::hosted_support::{HostedHost, bridge::BridgeIncoming};

use super::support::*;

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
    let (mut removed, removed_id) = register_bridge(&host, &token).await?;
    let (mut kept, _) = register_bridge(&host, &token).await?;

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

#[tokio::test]
async fn a_refused_command_says_why() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, work) = register_bridge(&host, &token).await?;
    let path = format!("/api/works/{work}/model");
    let change = json!({"model_id":"beta"});
    for (payload, shown) in [
        (
            json!({"error":"wait until the current turn ends"}),
            "remote work command rejected: wait until the current turn ends",
        ),
        (json!({}), "remote work command rejected"),
    ] {
        let answer = async {
            let command = bridge.next_message().await?;
            assert_eq!(command["type"], "set_model", "{command}");
            bridge
                .send_json(&json!({
                    "type":"response",
                    "request_id":command["request_id"],
                    "ok":false,
                    "payload":payload,
                }))
                .await
        };
        let (answered, response) = tokio::join!(
            answer,
            host.api_json(Method::POST, &path, &token, Some(&change))
        );
        answered?;
        let (status, body) = response?;
        assert_eq!(status, StatusCode::CONFLICT, "{body}");
        assert_eq!(body, shown);
    }
    let stopped = host.interrupt().await?;
    assert!(stopped.success(), "{}", stopped.stderr);
    Ok(())
}
