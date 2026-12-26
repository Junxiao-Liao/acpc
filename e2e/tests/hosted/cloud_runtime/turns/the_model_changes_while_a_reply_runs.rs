use acpc_e2e::hosted_support::agent_turns::HELD_TURN;

use super::super::support::*;

#[tokio::test]
async fn the_model_changes_while_a_reply_runs() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let (host, token) = (&boot.host, &boot.token);
    let chat = create_chat(host, token, json!({"title":"two models"})).await?;
    let chat = id_text(&chat)?;
    let request_id = Uuid::new_v4();
    let text = format!("{HELD_TURN}release");
    let request = TurnRequest {
        chat: &chat,
        token,
        text: &text,
        after_seq: 0,
        request_id: Some(request_id),
        wait: TURN_TIMEOUT,
    };
    let running = spawn_post_turn(host, request);
    wait_attempt_visible(host, &chat, token, request_id, &["generating"]).await?;

    let mut changes = host.open_sse("/api/cloud/catalog/changes", token).await?;
    expect_sse_data(&mut changes, "catalog_changed", SSE_WINDOW).await?;
    let body = json!({"harness":"beta","model":"beta-deep"});
    let switch = format!("/api/cloud/chats/{chat}/switch");
    let (status, refusal) = host
        .api_json(Method::POST, &switch, token, Some(&body))
        .await?;
    assert_eq!(status, StatusCode::OK, "{refusal}");
    let targets = format!("/api/cloud/chats/{chat}/targets");
    let shown = loop {
        expect_sse_data(&mut changes, "catalog_changed", SSE_WINDOW).await?;
        let (_, shown) = host.api_json(Method::GET, &targets, token, None).await?;
        assert_eq!(shown["model"], "beta-deep", "{shown}");
        if shown["effort_options"] != json!([]) {
            break shown;
        }
    };
    assert_eq!(shown["effort_options"][2]["value"], "high", "{shown}");
    let (_, attempt) = attempt(host, &chat, token, request_id).await?;
    assert_eq!(attempt["status"], "generating", "{attempt}");

    std::fs::write(boot.runtime_dir.join("release"), "")?;
    let (status, first) = finish_post(running).await?;
    assert_eq!(status, StatusCode::OK, "{first}");
    assert_eq!(answer_text(&first)?, "held answer");
    let request = TurnRequest {
        chat: &chat,
        token,
        text: "who answers now",
        after_seq: turn_len(&first),
        request_id: None,
        wait: TURN_TIMEOUT,
    };
    let (status, second) = post_turn(host, request).await?;
    assert_eq!(status, StatusCode::OK, "{second}");
    let answer = answer_text(&second)?;
    assert!(
        answer.starts_with("answer:sha256:02020:beta-deep:who answers now"),
        "{answer}"
    );
    Ok(())
}
