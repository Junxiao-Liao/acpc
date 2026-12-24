use super::support::*;

#[tokio::test]
async fn cloud_capacity_requires_target_model_budgets() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(false, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let project = create_project(host, token, json!({"title":"plain project"})).await?;
    let chat = create_chat(
        host,
        token,
        json!({"title":"plain chat","project_id":id_text(&project)?}),
    )
    .await?;
    let chat = id_text(&chat)?;
    let (status, body) = post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: "hello",
            after_seq: 0,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(
        status == StatusCode::PAYLOAD_TOO_LARGE
            && body == json!("hosted chat capacity is not configured"),
        "{status} {body}"
    );
    Ok(())
}
