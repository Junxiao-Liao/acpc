use acpc_e2e::hosted_support::agent_turns::HELD_TURN;

use super::super::support::*;

async fn assert_both_previews_follow_attempt(
    boot: &CloudBoot,
    chat: &str,
    request_id: Uuid,
) -> anyhow::Result<()> {
    let (host, token) = (&boot.host, &boot.token);
    let mut first_view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let mut second_view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    std::fs::write(boot.runtime_dir.join("release"), "")?;
    let mut seen = Vec::<String>::new();
    let deadline = Instant::now() + SSE_WINDOW;
    while Instant::now() < deadline && !seen.iter().any(|status| status == "saved") {
        let data = expect_sse_data(&mut first_view, "preview", SSE_WINDOW).await?;
        if let Some(status) = data.get("status").and_then(Value::as_str) {
            seen.push(status.to_owned());
        }
    }
    ensure!(
        seen.iter()
            .any(|status| matches!(status.as_str(), "generating" | "saving" | "saved")),
        "{seen:?}"
    );
    let data = expect_sse_data(&mut second_view, "preview", SSE_WINDOW).await?;
    ensure!(data.get("request_id") == Some(&json!(request_id)), "{data}");
    drop(first_view);
    drop(second_view);
    Ok(())
}

#[tokio::test]
async fn a_repeated_request_is_one_turn() -> anyhow::Result<()> {
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"keyed chat"})).await?;
    let chat = id_text(&chat)?;
    let slow_after = current_head(host, &chat, token).await?;
    let request_id = Uuid::new_v4();
    let text = format!("{HELD_TURN}release");
    let handle = spawn_post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: &text,
            after_seq: slow_after,
            request_id: Some(request_id),
            wait: TURN_TIMEOUT,
        },
    );
    wait_attempt_visible(host, &chat, token, request_id, &["starting", "generating"]).await?;
    assert_both_previews_follow_attempt(&boot, &chat, request_id).await?;
    let (status, committed) = finish_post(handle).await?;
    ensure!(status == StatusCode::OK, "{status} {committed}");
    let final_attempt = wait_attempt_finished(host, &chat, token, request_id).await?;
    ensure!(
        final_attempt.get("status") == Some(&json!("saved"))
            && final_attempt
                .get("turn_id")
                .and_then(Value::as_str)
                .is_some_and(|turn| !turn.is_empty()),
        "{final_attempt}"
    );
    let expected_head = committed
        .as_array()
        .and_then(|events| events.last())
        .and_then(|event| event.get("seq"))
        .and_then(Value::as_i64)
        .context("committed turn head missing")?;
    ensure!(
        final_attempt.get("head") == Some(&json!(expected_head)),
        "{final_attempt} head {expected_head}"
    );
    let (status, retried) = post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: &text,
            after_seq: slow_after,
            request_id: Some(request_id),
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(
        status == StatusCode::OK && retried == committed,
        "retry mismatch: {status} {retried} != {committed}"
    );
    let (status, retried_attempt) = attempt(host, &chat, token, request_id).await?;
    ensure!(
        status == StatusCode::OK
            && retried_attempt.get("turn_id") == final_attempt.get("turn_id")
            && retried_attempt.get("head") == Some(&json!(expected_head)),
        "{status} {retried_attempt} != {final_attempt}"
    );
    let (status, mismatch) = post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: "different",
            after_seq: slow_after,
            request_id: Some(request_id),
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {mismatch}");
    Ok(())
}
