use super::support::*;

const INTERRUPTED: &str = "Hosted chat attempt interrupted by host restart";

#[tokio::test]
async fn cloud_crash_attempt_fails_after_restart() -> anyhow::Result<()> {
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
    let pending = send_raw_prompt(&host, &chat, &token, "slow answer", 0, request_id).await?;
    wait_attempt_visible(
        &host,
        &chat,
        &token,
        request_id,
        &["starting", "generating"],
    )
    .await?;
    drop(pending);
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
    ensure!(status == StatusCode::CONFLICT, "{status} {retry}");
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
