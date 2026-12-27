use acpc_e2e::hosted_support::HostedHost;

use super::hosted_bridge_push_and_projects::{snapshot_at_head, work_event};
use super::support::*;

const MEBIBYTE: usize = 1024 * 1024;
const MOST_STATE_BYTES: usize = 16 * MEBIBYTE;
const MOST_STATE_EVENTS: usize = 4096;
const LONGEST_NAME: usize = 1000;

fn permission(work: Uuid, seq: i64, origin: &str) -> Value {
    let card = json!({
        "decision_id":Uuid::new_v4(),
        "title":"Run tests",
        "can_approve":true,
        "can_deny":true,
        "can_always_this_session":true,
        "origin":origin,
    });
    work_event(work, seq, "permission_requested", &json!({"card":card}))
}

fn worker_field(work: Uuid, seq: i64, field: &str, text: &str) -> Value {
    let mut update = json!({"sessionUpdate":"subagent_update","sessionId":"worker"});
    update[field] = json!(text);
    let rest = json!({"session_id":"worker","update":update});
    work_event(work, seq, "orchestration_update", &rest)
}

#[tokio::test]
async fn a_worker_that_gets_ever_more_fields_does_not_fill_the_memory() -> anyhow::Result<()> {
    const FIELDS: i64 = 8;
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, work) = register_bridge(&host, &token).await?;
    let text = "x".repeat(4 * MEBIBYTE);
    for seq in 1..=FIELDS {
        bridge
            .send_json(&worker_field(work, seq, &format!("field{seq}"), &text))
            .await?;
    }
    let snapshot = snapshot_at_head(&host, &token, work, FIELDS).await?;
    let kept = snapshot["state"].to_string().len();
    assert!(kept <= MOST_STATE_BYTES, "{kept} bytes of state are kept");
    Ok(())
}

#[tokio::test]
async fn a_computer_that_never_stops_asking_does_not_fill_the_memory() -> anyhow::Result<()> {
    const REQUESTS: i64 = 5200;
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut bridge, work) = register_bridge(&host, &token).await?;
    for seq in 1..REQUESTS {
        bridge.send_json(&permission(work, seq, "worker")).await?;
    }
    let long_name = "name ".repeat(LONGEST_NAME);
    bridge
        .send_json(&permission(work, REQUESTS, &long_name))
        .await?;
    let snapshot = snapshot_at_head(&host, &token, work, REQUESTS).await?;
    let kept = snapshot["state"].as_array().context("state")?.len();
    assert!(kept <= MOST_STATE_EVENTS, "{kept} events of state are kept");

    let (status, waiting) = host
        .api_json(Method::GET, "/api/attention", &token, None)
        .await?;
    assert_eq!(status, StatusCode::OK);
    let newest = waiting
        .as_array()
        .and_then(|rows| rows.last())
        .context("a waiting request")?;
    let origin = newest["origin"].as_str().context("origin")?;
    assert!(origin.starts_with("name name"), "{newest}");
    assert!(origin.chars().count() <= LONGEST_NAME + 1, "{newest}");
    Ok(())
}
