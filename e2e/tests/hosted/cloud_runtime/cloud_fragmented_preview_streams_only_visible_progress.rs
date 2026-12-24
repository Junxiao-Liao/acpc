use super::support::*;

#[tokio::test]
async fn cloud_fragmented_preview_streams_only_visible_progress() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"fragmented chat"})).await?;
    let chat = id_text(&chat)?;
    let request_id = Uuid::new_v4();
    let handle = spawn_post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: "fragmented answer",
            after_seq: 0,
            request_id: Some(request_id),
            wait: Duration::from_secs(20),
        },
    );
    wait_attempt_visible(host, &chat, token, request_id, &["generating"]).await?;
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let mut texts = Vec::<String>::new();
    let deadline = Instant::now() + SSE_WINDOW;
    while Instant::now() < deadline {
        let data = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
        if data.get("status") == Some(&json!("generating"))
            && let Some(text) = data.get("text").and_then(Value::as_str)
            && !text.is_empty()
        {
            texts.push(text.to_owned());
        }
        if texts.iter().any(|text| text.ends_with("part-three")) {
            break;
        }
    }
    drop(view);
    ensure!(
        texts.last().map(String::as_str) == Some("part-one part-two part-three"),
        "{texts:?}"
    );
    ensure!(
        texts.iter().all(|text| text.starts_with("part-one")),
        "{texts:?}"
    );
    ensure!(
        texts
            .iter()
            .all(|text| !text.contains("hidden thought") && !text.contains("hidden tool")),
        "{texts:?}"
    );
    let (status, fragmented) = finish_post(handle).await?;
    ensure!(status == StatusCode::OK, "{status} {fragmented}");
    ensure!(
        answer_text(&fragmented)? == "part-one part-two part-three",
        "{fragmented}"
    );
    Ok(())
}
