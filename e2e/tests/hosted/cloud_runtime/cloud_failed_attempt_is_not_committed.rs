use super::support::*;

#[tokio::test]
async fn cloud_failed_attempt_is_not_committed() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"failure chat"})).await?;
    let chat = id_text(&chat)?;
    let fail_head = current_head(host, &chat, token).await?;
    let failed_id = Uuid::new_v4();
    let (status, failure) = post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: "fail now",
            after_seq: fail_head,
            request_id: Some(failed_id),
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::BAD_GATEWAY, "{status} {failure}");
    let reason = failure.as_str().unwrap_or_default();
    ensure!(
        reason.starts_with("hosted chat turn failed: ")
            && reason.contains("exited with code 9")
            && !reason.contains('\n'),
        "{failure}"
    );
    ensure!(
        current_head(host, &chat, token).await? == fail_head,
        "failed turn partially committed"
    );
    let (status, attempt) = attempt(host, &chat, token, failed_id).await?;
    ensure!(
        status == StatusCode::OK
            && attempt.get("status") == Some(&json!("failed"))
            && attempt.get("error") == Some(&failure),
        "{status} {attempt}"
    );
    Ok(())
}

#[tokio::test]
async fn a_saved_cloud_chat_refuses_a_research() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let chat = create_chat(host, token, json!({"title":"no web"})).await?;
    let chat = id_text(&chat)?;
    let head = current_head(host, &chat, token).await?;
    let request_id = Uuid::new_v4();
    let (status, refusal) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/chats/{chat}/prompts"),
            token,
            Some(&json!({
                "text":"look it up",
                "after_seq":head,
                "request_id":request_id,
                "research":{"depth":"standard"},
            })),
        )
        .await?;
    assert_eq!(status, StatusCode::CONFLICT, "{refusal}");
    assert_eq!(
        refusal,
        "deep research needs web access, which chats on this server do not have"
    );
    assert_eq!(current_head(host, &chat, token).await?, head);
    let (status, attempt) = attempt(host, &chat, token, request_id).await?;
    assert_eq!(status, StatusCode::NOT_FOUND, "{attempt}");
    Ok(())
}
