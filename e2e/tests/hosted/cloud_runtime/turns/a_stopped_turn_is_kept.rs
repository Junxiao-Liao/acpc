use acpc_e2e::hosted_support::agent_turns::{HALF_AN_ANSWER, WRITE_UNTIL_STOPPED};

use super::super::support::*;

struct Writing {
    chat: String,
    request_id: Uuid,
}

async fn start_writing(host: &CloudHost, token: &str) -> anyhow::Result<Writing> {
    let chat = create_chat(host, token, json!({"title":"long reply"})).await?;
    let writing = Writing {
        chat: id_text(&chat)?,
        request_id: Uuid::new_v4(),
    };
    let mut view = host
        .open_sse(&format!("/api/cloud/chats/{}/preview", writing.chat), token)
        .await?;
    let body = json!({
        "text":WRITE_UNTIL_STOPPED,
        "after_seq":0,
        "request_id":writing.request_id,
    });
    let path = format!("/api/cloud/chats/{}/prompts", writing.chat);
    let (status, attempt) = host
        .api_json(Method::POST, &path, token, Some(&body))
        .await?;
    assert_eq!(status, StatusCode::ACCEPTED, "{attempt}");
    while expect_sse_data(&mut view, "preview", SSE_WINDOW).await?["text"] != HALF_AN_ANSWER {}
    Ok(writing)
}

async fn stop(
    host: &CloudHost,
    token: &str,
    chat: &str,
    attempt: Uuid,
) -> anyhow::Result<StatusCode> {
    let path = format!("/api/cloud/chats/{chat}/attempts/{attempt}/cancel");
    let (status, _) = host.api_json(Method::POST, &path, token, None).await?;
    Ok(status)
}

#[tokio::test]
async fn a_stopped_turn_is_kept() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let token = boot.token.clone();
    let foreign = native_login(&boot.host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let host = &boot.host;
    let Writing { chat, request_id } = start_writing(host, &token).await?;
    for (token, attempt) in [(&foreign, request_id), (&token, Uuid::new_v4())] {
        assert_eq!(
            stop(host, token, &chat, attempt).await?,
            StatusCode::NOT_FOUND
        );
    }
    assert_eq!(
        stop(host, &token, &chat, request_id).await?,
        StatusCode::NO_CONTENT
    );
    let ended = wait_attempt_finished(host, &chat, &token, request_id).await?;
    assert_eq!(
        (&ended["status"], &ended["head"]),
        (&json!("cancelled"), &json!(4)),
        "{ended}"
    );
    assert_eq!(
        stop(host, &token, &chat, request_id).await?,
        StatusCode::NOT_FOUND
    );
    let saved = events(host, &chat, &token, 0).await?;
    let kinds: Vec<_> = saved.iter().map(|event| &event["kind"]).collect();
    assert_eq!(
        kinds,
        [
            "prompt_submitted",
            "agent_update",
            "agent_update",
            "prompt_cancelled"
        ]
    );
    assert_eq!(saved[2]["update"]["content"]["text"], HALF_AN_ANSWER);
    let (status, turn) = post_turn(
        host,
        TurnRequest {
            chat: &chat,
            token: &token,
            text: "go on",
            after_seq: 4,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    assert_eq!(status, StatusCode::OK, "{turn}");
    assert!(answer_text(&turn)?.ends_with("go on:h2"), "{turn}");
    Ok(())
}

#[tokio::test]
async fn deleting_a_chat_ends_its_turn() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let Writing { chat, .. } = start_writing(host, token).await?;
    let path = format!("/api/cloud/chats/{chat}");
    let (status, answer) = host.api_json(Method::DELETE, &path, token, None).await?;
    assert_eq!(status, StatusCode::NO_CONTENT, "{answer}");
    let events = format!("{path}/events?after_seq=0");
    let (status, answer) = host.api_json(Method::GET, &events, token, None).await?;
    assert_eq!(status, StatusCode::NOT_FOUND, "{answer}");
    Ok(())
}

#[tokio::test]
async fn a_host_that_stops_keeps_the_reply() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let CloudBoot {
        directory: _directory,
        runtime,
        mut fixture,
        host,
        token,
        ..
    } = boot_cloud(true, false).await?;
    let Writing { chat, .. } = start_writing(&host, &token).await?;
    host.interrupt().await?;
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let saved = events(&host, &chat, &token, 0).await?;
    let [prompt, _, answer, end] = saved.as_slice() else {
        anyhow::bail!("{saved:?}");
    };
    assert_eq!(prompt["text"], WRITE_UNTIL_STOPPED);
    assert_eq!(answer["update"]["content"]["text"], HALF_AN_ANSWER);
    assert_eq!(end["kind"], "prompt_failed");
    assert_eq!(
        end["reason"],
        "the server stopped before this reply was finished"
    );
    Ok(())
}
