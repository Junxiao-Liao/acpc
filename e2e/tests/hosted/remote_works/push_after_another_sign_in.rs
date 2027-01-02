use acpc_e2e::hosted_support::{SECOND_NAME, native_auth};

use super::hosted_bridge_push_and_projects::{
    agent_update_event, authed, snapshot_at_head, work_event,
};
use super::support::*;

#[tokio::test]
async fn a_browser_gets_the_requests_of_the_person_who_signed_in_last() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let mut pushes = PushReceiver::start().await?;
    let fixture = VapidFixture::open(root.path()).await?;
    let host = fixture.start().await?;
    let first = native_auth(&host, OWNER_NAME).await?;
    let second = native_auth(&host, SECOND_NAME).await?;
    let browser = json!({
        "endpoint":format!("http://127.0.0.1:{}/push",pushes.port),
        "keys":{"p256dh":TEST_P256_PUB_B64,"auth":TEST_AUTH_B64},
    });
    for token in [&first, &second] {
        let subscribed =
            authed(&host, token, "POST", "/api/push/subscribe", Some(&browser)).await?;
        assert_eq!(subscribed.status, StatusCode::CREATED);
    }
    let mut decisions = Vec::new();
    let mut bridges = Vec::new();
    for token in [&first, &second] {
        let (mut bridge, work) = register_bridge_with(&host, token, &json!({"head":1})).await?;
        bridge
            .send_json(&agent_update_event(work, 1, "at work"))
            .await?;
        let decision = Uuid::new_v4();
        let card = json!({
            "decision_id":decision,
            "title":"Run tests",
            "can_approve":true,
            "can_deny":true,
            "can_always_this_session":true,
        });
        bridge
            .send_json(&work_event(
                work,
                2,
                "permission_requested",
                &json!({"card":card}),
            ))
            .await?;
        snapshot_at_head(&host, token, work, 2).await?;
        decisions.push(decision.simple().to_string());
        bridges.push(bridge);
    }
    assert_eq!(pushes.next_delivery().await?.topic, decisions[1]);
    Ok(())
}
