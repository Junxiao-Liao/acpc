use acpc_e2e::hosted_support::HostedHost;
use acpc_e2e::hosted_support::bridge::{HostedSocket, open_bridge_socket};
use futures_util::{SinkExt, StreamExt};
use tokio_tungstenite::MaybeTlsStream;
use tokio_tungstenite::tungstenite::Message;

use super::hosted_bridge_push_and_projects::{agent_update_event, snapshot_at_head, spawn_post};
use super::support::*;

const MEBIBYTE: usize = 1024 * 1024;

#[tokio::test]
async fn a_pasted_log_reaches_the_computer_whole() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, work) = register_bridge(&host, &token).await?;
    let log = "\"line\"\n".repeat(MEBIBYTE / 7);
    let path = format!("/api/works/{work}/prompts");
    let sending = spawn_post(&host, &token, &path, json!({"text":log}));
    let command = bridge.next_message().await?;
    assert_eq!(command["type"], "submit_prompt");
    assert!(command["text"] == log, "the text was changed");
    bridge
        .send_json(&json!({
            "type":"response",
            "request_id":command["request_id"],
            "ok":true,
            "payload":{"turn_id":Uuid::new_v4()},
        }))
        .await?;
    let (status, reply) = sending.await??;
    assert_eq!(status, StatusCode::ACCEPTED, "{reply}");
    Ok(())
}

async fn next_json(computer: &mut HostedSocket) -> anyhow::Result<Value> {
    loop {
        let frame = timeout(DEADLINE, computer.next()).await?;
        if let Message::Text(text) = frame.context("the host closed the bridge")?? {
            return Ok(serde_json::from_str(&text)?);
        }
    }
}

async fn wait_for_first_byte(computer: &HostedSocket) -> anyhow::Result<()> {
    let MaybeTlsStream::Plain(stream) = computer.get_ref() else {
        anyhow::bail!("the test host has no TLS");
    };
    timeout(DEADLINE, stream.peek(&mut [0])).await??;
    Ok(())
}

#[tokio::test]
async fn a_long_prompt_arrives_while_the_computer_sends_much() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let mut computer = open_bridge_socket(&host, &token).await?;
    let work = Uuid::new_v4();
    let registration = json!({"type":"register","id":work,"title":"","harness":"local","cwd":"/"});
    computer
        .send(Message::Text(registration.to_string().into()))
        .await?;
    assert_eq!(next_json(&mut computer).await?["type"], "registered");
    computer.send(Message::Ping("still there".into())).await?;
    let pong = timeout(DEADLINE, computer.next())
        .await?
        .context("pong")??;
    assert_eq!(pong, Message::Pong("still there".into()));

    let log = "\"line\"\n".repeat(4 * MEBIBYTE / 8);
    let path = format!("/api/works/{work}/prompts");
    let sending = spawn_post(&host, &token, &path, json!({"text":log}));
    wait_for_first_byte(&computer).await?;
    let output = "x".repeat(15 * MEBIBYTE);
    for seq in 1..=3 {
        let event = agent_update_event(work, seq, &output).to_string();
        timeout(DEADLINE, computer.send(Message::Text(event.into())))
            .await
            .context("the host stopped reading while it sends a prompt")??;
    }
    let command = next_json(&mut computer).await?;
    assert!(command["text"] == log, "the text was changed");
    let answer = json!({"type":"response","request_id":command["request_id"],"ok":true});
    computer
        .send(Message::Text(answer.to_string().into()))
        .await?;
    assert_eq!(sending.await??.0, StatusCode::ACCEPTED);
    Ok(())
}

#[tokio::test]
async fn only_a_signed_in_person_may_send_much() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, _) = HostedHost::start_and_login(root.path()).await?;
    let much = json!({"email":"x".repeat(64 * 1024)});
    let refused = host
        .raw_request("POST", "/api/auth/otp/request", &[], Some(&much))
        .await?;
    assert_eq!(refused.status, StatusCode::BAD_REQUEST);
    Ok(())
}

#[tokio::test]
async fn a_long_message_after_the_end_of_a_sign_in_still_gets_an_answer() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, _) = HostedHost::start_and_login(root.path()).await?;
    let message = json!({"text":"x".repeat(4 * MEBIBYTE)});
    let path = format!("/api/works/{}/prompts", Uuid::new_v4());
    let answer = host.raw_request("POST", &path, &[], Some(&message)).await?;
    assert_eq!(answer.status, StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn the_beginning_of_a_very_large_session_is_dropped_in_the_open() -> anyhow::Result<()> {
    const LARGE_EVENTS: i64 = 5;
    const NEWEST: i64 = LARGE_EVENTS + 1;
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, work) = register_bridge(&host, &token).await?;
    let text = "x".repeat(15 * MEBIBYTE);
    for seq in 1..=LARGE_EVENTS {
        bridge
            .send_json(&agent_update_event(work, seq, &text))
            .await?;
    }
    bridge
        .send_json(&agent_update_event(work, NEWEST, "end"))
        .await?;
    let tail = format!("/api/works/{work}/events?after_seq={LARGE_EVENTS}");
    timeout(DEADLINE, async {
        while host.api_json(Method::GET, &tail, &token, None).await?.1 == json!([]) {
            sleep(Duration::from_millis(20)).await;
        }
        Ok::<_, anyhow::Error>(())
    })
    .await??;
    let newest = snapshot_at_head(&host, &token, work, NEWEST).await?;
    assert_eq!(newest["floor"], NEWEST);
    assert_eq!(newest["oldest"], 2);
    let earlier = format!("/api/works/{work}/snapshot?before={NEWEST}");
    let (status, earlier) = host.api_json(Method::GET, &earlier, &token, None).await?;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(earlier["head"], LARGE_EVENTS);
    assert!(earlier["events"][0]["update"]["content"]["text"] == text);
    bridge
        .send_json(&agent_update_event(work, NEWEST + 2, "a gap"))
        .await?;
    bridge.wait_closed().await?;
    Ok(())
}
