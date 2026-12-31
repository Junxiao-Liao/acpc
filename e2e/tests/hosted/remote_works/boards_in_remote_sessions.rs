use acpc_e2e::hosted_support::HostedHost;
use futures_util::join;

use super::support::*;

const NO_BOARDS: &str = "update acpc on that computer to use its boards here";

async fn asked(
    host: &HostedHost,
    token: &str,
    bridge: &mut BridgeSocket,
    (method, path, body): (Method, String, Option<Value>),
    payload: Value,
) -> anyhow::Result<(Value, StatusCode, Value)> {
    let answered = async {
        let mut message = bridge.next_message().await?;
        let request_id = message["request_id"].take();
        let response = json!({
            "type":"response",
            "request_id":request_id,
            "ok":true,
            "payload":payload,
        });
        bridge.send_json(&response).await?;
        anyhow::Ok(message)
    };
    let request = host.api_json(method, &path, token, body.as_ref());
    let (message, reply) = join!(answered, request);
    let (status, reply) = reply?;
    Ok((message?, status, reply))
}

#[tokio::test]
async fn boards_are_read_and_written_through_a_client_that_has_them() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (_older, older_id) =
        register_bridge_that_offers(&host, &token, &["set_mode", "deep_research"]).await?;
    let post = json!({"text":"use port 5000","to":["alpha"]});
    let boards = format!("/api/works/{older_id}/boards");
    for (method, path, body) in [
        (Method::GET, boards.clone(), None),
        (Method::GET, format!("{boards}/swarm/posts"), None),
        (Method::POST, format!("{boards}/swarm/posts"), Some(&post)),
    ] {
        let (status, refusal) = host.api_json(method, &path, &token, body).await?;
        assert_eq!(status, StatusCode::CONFLICT, "{path}: {refusal}");
        assert_eq!(refusal, NO_BOARDS, "{path}");
    }

    let (mut bridge, id) = register_bridge_that_offers(&host, &token, &["swarm"]).await?;
    let boards = format!("/api/works/{id}/boards");
    let posts = format!("{boards}/swarm%20two/posts");
    let listed = json!([{"name":"swarm two","members":["lead","alpha"],"posts":1}]);
    let read = json!({"members":["lead","alpha"],"posts":[]});
    let posted = json!({"number":2,"pushed":["alpha"]});
    for (request, sent, payload, expected) in [
        (
            (Method::GET, boards.clone(), None),
            json!({"type":"list_boards","request_id":null}),
            listed,
            StatusCode::OK,
        ),
        (
            (Method::GET, format!("{posts}?after=7"), None),
            json!({"type":"read_board","request_id":null,"board":"swarm two","after":7}),
            read,
            StatusCode::OK,
        ),
        (
            (Method::POST, posts.clone(), Some(post)),
            json!({
                "type":"post_to_board",
                "request_id":null,
                "board":"swarm two",
                "text":"use port 5000",
                "to":["alpha"],
            }),
            posted,
            StatusCode::CREATED,
        ),
    ] {
        let (message, status, reply) =
            asked(&host, &token, &mut bridge, request, payload.clone()).await?;
        assert_eq!(message, sent);
        assert_eq!(status, expected, "{reply}");
        assert_eq!(reply, payload);
    }

    let stranger = host
        .api_json(Method::GET, &boards, "not-a-token", None)
        .await?;
    assert_eq!(stranger.0, StatusCode::UNAUTHORIZED, "{}", stranger.1);
    Ok(())
}
