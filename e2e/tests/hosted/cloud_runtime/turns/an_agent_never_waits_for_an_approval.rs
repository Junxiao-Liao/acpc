use super::super::support::*;

#[tokio::test]
async fn an_agent_never_waits_for_an_approval() -> anyhow::Result<()> {
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let chat = create_chat(host, token, json!({"title":"nobody is asked"})).await?;
    let (status, turn) = post_turn(
        host,
        TurnRequest {
            chat: &id_text(&chat)?,
            token,
            text: "permission please",
            after_seq: 0,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{turn}");
    assert!(turn.to_string().contains("permission accepted"), "{turn}");
    Ok(())
}
