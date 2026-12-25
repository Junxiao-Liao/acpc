use acpc_e2e::hosted_support::HostedHost;
use acpc_e2e::orchestration_support::research::QUESTION;

use super::hosted_bridge_push_and_projects::spawn_post;
use super::support::*;

async fn sent_to_client(
    host: &HostedHost,
    token: &str,
    bridge: &mut BridgeSocket,
    path: &str,
    body: Value,
) -> anyhow::Result<Value> {
    let post = spawn_post(host, token, path, body);
    let mut message = bridge.next_message().await?;
    let request_id = message["request_id"].take();
    bridge
        .send_json(&json!({
            "type":"response",
            "request_id":request_id,
            "ok":true,
            "payload":{"turn_id":Uuid::new_v4()},
        }))
        .await?;
    let (status, reply) = post.await??;
    ensure!(status == StatusCode::ACCEPTED, "{status} {reply}");
    Ok(message)
}

#[tokio::test]
async fn only_a_client_that_can_research_is_asked_to() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut older, older_id) =
        register_bridge_that_offers(&host, &token, &["set_mode", "file_search"]).await?;
    let (mut newer, newer_id) =
        register_bridge_that_offers(&host, &token, &["deep_research"]).await?;
    let older_path = format!("/api/works/{older_id}/prompts");
    let newer_path = format!("/api/works/{newer_id}/prompts");
    let research = json!({"text":QUESTION,"research":{"depth":"deep"}});
    let post = |path: String, body: Value| {
        let (host, token) = (&host, &token);
        async move { host.api_json(Method::POST, &path, token, Some(&body)).await }
    };

    let (status, refusal) = post(older_path.clone(), research.clone()).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{refusal}");
    assert_eq!(
        refusal,
        "update acpc on that computer to use deep research there"
    );
    for (body, status) in [
        (
            json!({"text":QUESTION,"research":{"depth":"endless"}}),
            StatusCode::BAD_REQUEST,
        ),
        (
            json!({"text":" ","research":{"depth":"deep"}}),
            StatusCode::BAD_REQUEST,
        ),
    ] {
        let refused = post(newer_path.clone(), body.clone()).await?;
        assert_eq!(refused.0, status, "{body}: {}", refused.1);
    }

    let ordinary = json!({"text":"hello"});
    for (bridge, path) in [(&mut older, &older_path), (&mut newer, &newer_path)] {
        let sent = sent_to_client(&host, &token, bridge, path, ordinary.clone()).await?;
        assert_eq!(
            sent,
            json!({"type":"submit_prompt","request_id":null,"text":"hello"})
        );
    }
    let continued = json!({"depth":"standard","continues":Uuid::new_v4()});
    for (text, research) in [(QUESTION, json!({"depth":"deep"})), ("", continued)] {
        let body = json!({"text":text,"research":research});
        let sent = sent_to_client(&host, &token, &mut newer, &newer_path, body).await?;
        assert_eq!(
            sent,
            json!({"type":"submit_prompt","request_id":null,"text":text,"research":research})
        );
    }
    Ok(())
}
