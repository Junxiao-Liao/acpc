use acpc_e2e::hosted_support::agent_turns::HELD_TURN;

use super::super::support::*;
use acpc_e2e::waiting::LONGEST_WAIT;

#[tokio::test]
async fn a_turn_without_request_id() -> anyhow::Result<()> {
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let chat = create_chat(host, token, json!({"title":"immediate chat"})).await?;
    let chat = id_text(&chat)?;
    let immediate_head = current_head(host, &chat, token).await?;
    let handle = spawn_post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token,
            text: &format!("{HELD_TURN}release"),
            after_seq: immediate_head,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    );
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{chat}/preview"), token)
        .await?;
    let mut immediate_seen = None;
    let deadline = Instant::now() + LONGEST_WAIT;
    while Instant::now() < deadline {
        let data = expect_sse_data(&mut view, "preview", SSE_WINDOW).await?;
        let active = data
            .get("status")
            .and_then(Value::as_str)
            .is_some_and(|status| {
                matches!(status, "starting" | "compacting" | "generating" | "saving")
            });
        if active {
            immediate_seen = Some(data);
            break;
        }
    }
    drop(view);
    std::fs::write(boot.runtime_dir.join("release"), "")?;
    let seen = immediate_seen.context("attempt without a request id was not visible")?;
    ensure!(
        seen.get("turn_id")
            .and_then(Value::as_str)
            .is_some_and(|turn| !turn.is_empty()),
        "{seen}"
    );
    let (status, immediate) = finish_post(handle).await?;
    ensure!(status == StatusCode::OK, "{status} {immediate}");
    ensure!(
        immediate
            .as_array()
            .and_then(|events| events.first())
            .and_then(|event| event.get("seq"))
            == Some(&json!(immediate_head + 1)),
        "{immediate}"
    );
    Ok(())
}
