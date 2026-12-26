use acpc_e2e::hosted_support::HostedHost;

use super::hosted_bridge_push_and_projects::{agent_update_event, snapshot_at_head, spawn_post};
use super::support::*;

const MEBIBYTE: usize = 1024 * 1024;

#[tokio::test]
async fn a_pasted_log_reaches_the_computer_whole() -> anyhow::Result<()> {
    let root = TempDir::new()?;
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

#[tokio::test]
async fn only_a_signed_in_person_may_send_much() -> anyhow::Result<()> {
    let root = TempDir::new()?;
    let (host, _) = HostedHost::start_and_login(root.path()).await?;
    let much = "x".repeat(100 * 1024);
    for (path, expected) in [
        ("/api/auth/otp/request", StatusCode::BAD_REQUEST),
        ("/api/works", StatusCode::UNAUTHORIZED),
    ] {
        let sent = host
            .client
            .post(host.url(path))
            .json(&json!({"email":much}))
            .timeout(DEADLINE)
            .send()
            .await?;
        assert_eq!(sent.status(), expected, "{path}");
    }
    Ok(())
}

#[tokio::test]
async fn the_beginning_of_a_very_large_session_is_dropped_in_the_open() -> anyhow::Result<()> {
    const LARGE_EVENTS: i64 = 5;
    const NEWEST: i64 = LARGE_EVENTS + 1;
    let root = TempDir::new()?;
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
