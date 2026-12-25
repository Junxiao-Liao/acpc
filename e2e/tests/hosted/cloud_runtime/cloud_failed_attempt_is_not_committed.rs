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
