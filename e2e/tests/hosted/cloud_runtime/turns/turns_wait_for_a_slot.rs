use acpc_e2e::hosted_support::agent_turns::HELD_TURN;

use super::super::support::*;

struct Asked {
    chat: String,
    request_id: Uuid,
}

async fn ask(host: &CloudHost, token: &str, text: &str) -> anyhow::Result<Asked> {
    let chat = create_chat(host, token, json!({"title":text})).await?;
    let asked = Asked {
        chat: id_text(&chat)?,
        request_id: Uuid::new_v4(),
    };
    let body = json!({"text":text,"after_seq":0,"request_id":asked.request_id});
    let path = format!("/api/cloud/chats/{}/prompts", asked.chat);
    let (status, attempt) = host
        .api_json(Method::POST, &path, token, Some(&body))
        .await?;
    assert_eq!(status, StatusCode::ACCEPTED, "{attempt}");
    assert_eq!(attempt["status"], "starting", "{attempt}");
    Ok(asked)
}

async fn status_of(host: &CloudHost, token: &str, asked: &Asked) -> anyhow::Result<Value> {
    let (status, body) = attempt(host, &asked.chat, token, asked.request_id).await?;
    assert_eq!(status, StatusCode::OK, "{body}");
    Ok(body["status"].clone())
}

#[tokio::test]
async fn turns_wait_for_a_slot() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let busy = boot.token.clone();
    let other = native_login(&boot.host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let host = &boot.host;
    let slots = (2 * std::thread::available_parallelism()?.get()).max(8);
    let mut held = Vec::new();
    for number in 0..slots {
        let turn = ask(host, &busy, &format!("{HELD_TURN}release-{number}")).await?;
        held.push(turn);
    }
    for turn in &held {
        wait_attempt_visible(host, &turn.chat, &busy, turn.request_id, &["generating"]).await?;
    }
    let queued = ask(host, &busy, "asked first").await?;
    let given_up = ask(host, &busy, "not needed").await?;
    let next = ask(host, &other, "asked last").await?;

    let path = format!(
        "/api/cloud/chats/{}/attempts/{}/cancel",
        given_up.chat, given_up.request_id
    );
    let (status, _) = host.api_json(Method::POST, &path, &busy, None).await?;
    assert_eq!(status, StatusCode::NO_CONTENT);
    let ended = wait_attempt_finished(host, &given_up.chat, &busy, given_up.request_id).await?;
    assert_eq!(ended["status"], "cancelled", "{ended}");
    for (token, turn) in [(&busy, &queued), (&other, &next)] {
        assert_eq!(status_of(host, token, turn).await?, "starting");
    }

    std::fs::write(boot.runtime_dir.join("release-0"), "")?;
    let answered = wait_attempt_finished(host, &next.chat, &other, next.request_id).await?;
    assert_eq!(answered["status"], "saved", "{answered}");
    for number in 1..slots {
        std::fs::write(boot.runtime_dir.join(format!("release-{number}")), "")?;
    }
    for turn in held.iter().chain([&queued]) {
        let answered = wait_attempt_finished(host, &turn.chat, &busy, turn.request_id).await?;
        assert_eq!(answered["status"], "saved", "{answered}");
    }
    let prompts = read_jsonl(&boot.runtime_dir.join("prompts.jsonl"))?;
    let order: Vec<_> = prompts
        .iter()
        .filter_map(|prompt| prompt["message"].as_str())
        .filter(|message| message.starts_with("asked"))
        .collect();
    assert_eq!(order, ["asked last", "asked first"]);
    Ok(())
}
