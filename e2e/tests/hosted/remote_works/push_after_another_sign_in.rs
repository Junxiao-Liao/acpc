use acpc_e2e::hosted_support::{SECOND_EMAIL, native_auth};

use super::hosted_bridge_push_and_projects::{authed, work_event};
use super::support::*;

#[tokio::test]
async fn a_browser_gets_the_requests_of_the_person_who_signed_in_last() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let mut pushes = PushReceiver::start().await?;
    let mut fixture = VapidFixture::open(root.path()).await?;
    let host = fixture.start().await?;
    let first = native_auth(&host, &mut fixture.smtp, OWNER_EMAIL).await?;
    let second = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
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
        let (mut bridge, work) = register_bridge(&host, token).await?;
        sleep(Duration::from_millis(1500)).await;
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
                1,
                "permission_requested",
                &json!({"card":card}),
            ))
            .await?;
        decisions.push(decision.simple().to_string());
        bridges.push(bridge);
    }
    assert_eq!(pushes.next_delivery().await?.topic, decisions[1]);
    Ok(())
}
