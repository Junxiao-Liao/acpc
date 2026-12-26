use acpc_e2e::hosted_support::agent_turns::LONG_ANSWER;

use super::super::support::*;

struct Shown {
    text: String,
    prompt: Option<String>,
    longest_piece: usize,
}

async fn watch_reply(view: &mut SseReader) -> anyhow::Result<Shown> {
    let mut shown = Shown {
        text: String::new(),
        prompt: None,
        longest_piece: 0,
    };
    loop {
        let event = expect_sse_data(view, "preview", SSE_WINDOW).await?;
        if let Some(prompt) = event["prompt"].as_str() {
            shown.prompt = Some(prompt.to_owned());
            shown.text.clear();
        }
        if let Some(piece) = event["text"].as_str() {
            ensure!(
                event["start"].as_u64() == Some(shown.text.encode_utf16().count() as u64),
                "piece does not continue the text: {event}"
            );
            shown.text.push_str(piece);
            shown.longest_piece = shown.longest_piece.max(piece.len());
        }
        if event["status"] == "saved" {
            return Ok(shown);
        }
    }
}

#[tokio::test]
async fn previews_send_only_new_text() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let chat = create_chat(host, token, json!({"title":"fragmented chat"})).await?;
    let chat = id_text(&chat)?;
    let preview = format!("/api/cloud/chats/{chat}/preview");
    let mut view = host.open_sse(&preview, token).await?;
    let idle = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
    assert_eq!(idle, json!({"status":"idle"}));

    let ask = |text, after_seq| TurnRequest {
        chat: &chat,
        token,
        text,
        after_seq,
        request_id: None,
        wait: TURN_TIMEOUT,
    };
    let turn = spawn_post_turn(host, ask("fragmented answer", 0));
    let shown = watch_reply(&mut view).await?;
    assert_eq!(shown.prompt.as_deref(), Some("fragmented answer"));
    assert_eq!(shown.text, "part-one part-two part-three");
    assert!(shown.longest_piece < shown.text.len(), "{}", shown.text);
    let (status, turn) = finish_post(turn).await?;
    assert_eq!((status, answer_text(&turn)?), (StatusCode::OK, shown.text));

    let head = turn_len(&turn);
    let turn = spawn_post_turn(host, ask(LONG_ANSWER, head));
    let shown = watch_reply(&mut view).await?;
    let (status, turn) = finish_post(turn).await?;
    assert_eq!(status, StatusCode::OK, "{turn}");
    assert!(shown.text.len() > 128 * 1024, "{}", shown.text.len());
    assert!(shown.text == answer_text(&turn)?, "the shown text was cut");
    Ok(())
}
