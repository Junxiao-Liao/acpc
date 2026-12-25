use super::support::*;

#[tokio::test]
async fn cloud_disconnected_keyed_attempt_commits_atomically() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"disconnect chat"})).await?;
    let chat = id_text(&chat)?;
    let disconnect_head = current_head(host, &chat, token).await?;
    let disconnect_id = Uuid::new_v4();
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let disconnected = send_raw_prompt(
        host,
        &chat,
        token,
        "slow save",
        disconnect_head,
        disconnect_id,
    )
    .await?;
    let mut terminal = None;
    let deadline = Instant::now() + Duration::from_secs(15);
    while Instant::now() < deadline {
        let data = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
        if data.get("request_id") == Some(&json!(disconnect_id))
            && data
                .get("status")
                .and_then(Value::as_str)
                .is_some_and(|status| matches!(status, "saving" | "saved"))
        {
            terminal = data
                .get("status")
                .and_then(Value::as_str)
                .map(str::to_owned);
            break;
        }
    }
    ensure!(
        matches!(terminal.as_deref(), Some("saving" | "saved")),
        "attempt did not reach saving"
    );
    drop(view);
    drop(disconnected);
    let deadline = Instant::now() + Duration::from_secs(8);
    let mut committed = false;
    while Instant::now() < deadline {
        let count = events(host, &chat, token, disconnect_head).await?.len();
        ensure!(
            count == 0 || count == 63,
            "partial turn became visible: {count}"
        );
        if count == 63 {
            committed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    ensure!(committed, "disconnected caller prevented committed turn");
    let disconnected_attempt = wait_attempt_finished(host, &chat, token, disconnect_id).await?;
    ensure!(
        disconnected_attempt.get("status") == Some(&json!("saved")),
        "{disconnected_attempt}"
    );
    Ok(())
}
