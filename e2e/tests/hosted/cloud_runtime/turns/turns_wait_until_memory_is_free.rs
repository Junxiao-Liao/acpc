use acpc_e2e::hosted_support::agent_turns::HELD_TURN;

use super::super::support::*;

const SLOTS: u64 = 2;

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

#[tokio::test]
async fn turns_wait_until_memory_is_free() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud_with_room_for(SLOTS).await?;
    let busy = boot.token.clone();
    let other = native_login(&boot.host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let host = &boot.host;
    let mut held = Vec::new();
    for number in 0..SLOTS {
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
        let (_, waiting) = attempt(host, &turn.chat, token, turn.request_id).await?;
        assert_eq!(waiting["status"], "waiting", "{waiting}");
        let ahead = u64::from(turn.chat == queued.chat);
        assert_eq!(waiting["waiting_behind"], ahead, "{waiting}");
    }

    std::fs::write(boot.runtime_dir.join("release-0"), "")?;
    let answered = wait_attempt_finished(host, &next.chat, &other, next.request_id).await?;
    assert_eq!(answered["status"], "saved", "{answered}");
    for number in 1..SLOTS {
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

#[tokio::test]
async fn a_waiting_message_is_answered_after_a_restart() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let CloudBoot {
        directory: _directory,
        runtime_dir,
        runtime,
        fixture,
        host,
        token,
        ..
    } = boot_cloud_with_room_for(1).await?;
    let held = ask(&host, &token, &format!("{HELD_TURN}release")).await?;
    wait_attempt_visible(&host, &held.chat, &token, held.request_id, &["generating"]).await?;
    let waiting = ask(&host, &token, "asked before the restart").await?;
    host.stop().await?;
    std::fs::write(runtime_dir.join("release"), "")?;
    let host = fixture.start(&runtime).await?;
    let ended = wait_attempt_finished(&host, &waiting.chat, &token, waiting.request_id).await?;
    assert_eq!(ended["status"], "saved", "{ended}");
    let (_, lost) = attempt(&host, &held.chat, &token, held.request_id).await?;
    assert_eq!(lost["status"], "failed", "{lost}");
    Ok(())
}

#[tokio::test]
async fn an_unused_temporary_chat_gives_way() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud_with_room_for(1).await?;
    let (host, token) = (&boot.host, &boot.token);
    let (status, temporary) = host
        .api_json(Method::POST, "/api/secret-chats", token, None)
        .await?;
    assert_eq!(status, StatusCode::CREATED, "{temporary}");
    let asked = ask(host, token, "needs the memory").await?;
    let ended = wait_attempt_finished(host, &asked.chat, token, asked.request_id).await?;
    assert_eq!(ended["status"], "saved", "{ended}");
    let path = format!("/api/secret-chats/{}/status", id_text(&temporary)?);
    let (status, _) = host.api_json(Method::GET, &path, token, None).await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    Ok(())
}
