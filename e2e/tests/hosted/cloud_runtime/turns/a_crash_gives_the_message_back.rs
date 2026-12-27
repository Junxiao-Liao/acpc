use super::super::support::*;

const INTERRUPTED: &str = "the server restarted before this reply was finished";

#[tokio::test]
async fn a_crash_gives_the_message_back() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let CloudBoot {
        runtime,
        mut fixture,
        host,
        token,
        ..
    } = boot;
    let chat = create_chat(&host, &token, json!({"title":"crash chat"})).await?;
    let chat = id_text(&chat)?;
    let request_id = Uuid::new_v4();
    let mut sent = send_raw_prompt(&host, &chat, &token, "slow answer", 0, request_id).await?;
    let mut answer = String::new();
    timeout(TURN_TIMEOUT, sent.read_to_string(&mut answer)).await??;
    ensure!(answer.starts_with("HTTP/1.1 202"), "{answer}");
    wait_attempt_visible(&host, &chat, &token, request_id, &["generating"]).await?;
    host.stop().await?;
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let (status, attempt) = attempt(&host, &chat, &token, request_id).await?;
    ensure!(
        status == StatusCode::OK
            && attempt.get("status") == Some(&json!("failed"))
            && attempt.get("error") == Some(&json!(INTERRUPTED)),
        "{status} {attempt}"
    );
    ensure!(
        attempt.get("prompt") == Some(&json!("slow answer"))
            && attempt.get("head") == Some(&json!(0)),
        "{attempt}"
    );
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), &token)
        .await?;
    let shown = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
    ensure!(shown == attempt, "{shown}");
    drop(view);
    let (status, retry) = post_turn(
        &host,
        TurnRequest {
            chat: &chat,
            token: &token,
            text: "slow answer",
            after_seq: 0,
            request_id: Some(request_id),
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(
        status == StatusCode::BAD_GATEWAY && retry == attempt,
        "{status} {retry}"
    );
    ensure!(
        events(&host, &chat, &token, 0).await?.is_empty(),
        "crashed attempt committed events"
    );
    let (status, turn) = post_turn(
        &host,
        TurnRequest {
            chat: &chat,
            token: &token,
            text: "asked again",
            after_seq: 0,
            request_id: Some(Uuid::new_v4()),
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {turn}");
    ensure!(turn_len(&turn) > 0, "{turn}");
    Ok(())
}
