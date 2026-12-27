use acpc_e2e::hosted_support::HostedHost;

use super::hosted_bridge_push_and_projects::work_event;
use super::support::*;

const FIRST_TURN: &str = "11111111-1111-4111-8111-111111111111";

async fn register(
    host: &HostedHost,
    token: &str,
    id: Uuid,
    title: &str,
) -> anyhow::Result<BridgeSocket> {
    let mut bridge = BridgeSocket::connect(host, token).await?;
    bridge
        .send_json(&json!({
            "type":"register",
            "id":id,
            "title":title,
            "harness":"codex",
            "computer":"workstation",
            "cwd":"/work/demo",
        }))
        .await?;
    let registered = bridge.next_message().await?;
    ensure!(registered["type"] == "registered", "{registered}");
    Ok(bridge)
}

async fn work(host: &HostedHost, token: &str, id: Uuid) -> anyhow::Result<Value> {
    let (status, body) = host
        .api_json(Method::GET, "/api/works", token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {body}");
    body.as_array()
        .and_then(|works| works.iter().find(|work| work["id"] == json!(id)))
        .cloned()
        .context("the shared session is not listed")
}

async fn work_when(
    host: &HostedHost,
    token: &str,
    id: Uuid,
    working: bool,
) -> anyhow::Result<Value> {
    let deadline = Instant::now() + DEADLINE;
    loop {
        let summary = work(host, token, id).await?;
        if summary["working"] == json!(working) {
            return Ok(summary);
        }
        ensure!(Instant::now() < deadline, "still not {working}: {summary}");
        sleep(Duration::from_millis(20)).await;
    }
}

fn prompt(id: Uuid, seq: i64, text: &str) -> Value {
    work_event(
        id,
        seq,
        "prompt_submitted",
        &json!({"turn_id":FIRST_TURN,"text":text}),
    )
}

#[tokio::test]
async fn a_shared_session_tells_its_computer_title_and_progress() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let id = Uuid::new_v4();
    let mut bridge = register(&host, &token, id, "").await?;

    let waiting = work(&host, &token, id).await?;
    assert_eq!(waiting["computer"], "workstation");
    assert_eq!(waiting["title"], "Local session");
    assert_eq!(waiting["working"], false);

    bridge
        .send_json(&prompt(
            id,
            1,
            "Fix the flaky login test\nIt fails twice a day",
        ))
        .await?;
    let working = work_when(&host, &token, id, true).await?;
    assert_eq!(working["title"], "Fix the flaky login test");
    assert!(working["last_activity_ms"].as_i64() >= waiting["last_activity_ms"].as_i64());

    drop(bridge);
    let mut bridge = register(&host, &token, id, "").await?;
    let resumed = work(&host, &token, id).await?;
    assert_eq!(resumed["title"], "Fix the flaky login test");
    assert_eq!(resumed["working"], true);
    assert_eq!(resumed["last_activity_ms"], working["last_activity_ms"]);

    bridge
        .send_json(&work_event(
            id,
            2,
            "prompt_finished",
            &json!({"turn_id":FIRST_TURN}),
        ))
        .await?;
    let finished = work_when(&host, &token, id, false).await?;
    assert_eq!(finished["title"], "Fix the flaky login test");
    Ok(())
}

#[tokio::test]
async fn a_title_given_by_the_computer_stays() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let id = Uuid::new_v4();
    let mut bridge = register(&host, &token, id, "Release notes").await?;
    bridge
        .send_json(&prompt(id, 1, "Shorten the second part"))
        .await?;
    let summary = work_when(&host, &token, id, true).await?;
    assert_eq!(summary["title"], "Release notes");
    Ok(())
}
