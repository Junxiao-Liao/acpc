pub use acpc_e2e::hosted_support::{
    bridge::{BridgeSocket, OWNER_NAME, TEST_AUTH_B64, TEST_P256_PUB_B64, VapidFixture},
    push::PushReceiver,
};
use acpc_e2e::waiting::LONGEST_WAIT;
pub use acpc_e2e::{
    acpc_world::AcpcWorld,
    fake_acp_spec::{FakeModelSpec, Scenario},
    process::CliSession,
    resolve_acpc_bin, resolve_acpc_host_bin, resolve_fake_acp_bin, workspace_root,
};
pub use anyhow::{Context, ensure};
pub use reqwest::{Method, StatusCode};
pub use serde_json::{Value, json};
pub use std::time::Duration;
pub use tempfile::TempDir;
pub use tokio::time::{Instant, sleep, timeout};
pub use uuid::Uuid;
pub const DEADLINE: Duration = LONGEST_WAIT;
pub const CASE_ONE_BUDGET: Duration = Duration::from_secs(150);
pub const CASE_TWO_BUDGET: Duration = Duration::from_secs(150);
pub struct LocalHost {
    pub _process: CliSession,
    pub base: String,
    pub client: reqwest::Client,
}
pub async fn api_json(
    client: &reqwest::Client,
    base: &str,
    method: Method,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> anyhow::Result<(StatusCode, Value)> {
    let mut request = client
        .request(method, format!("{base}{path}"))
        .bearer_auth(token)
        .timeout(DEADLINE);
    if let Some(body) = body {
        request = request.json(body);
    }
    let response = request.send().await?;
    let status = response.status();
    let text = response.text().await?;
    let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
    Ok((status, value))
}

pub async fn register_bridge(
    host: &acpc_e2e::hosted_support::HostedHost,
    token: &str,
) -> anyhow::Result<(BridgeSocket, Uuid)> {
    register_bridge_that_offers(host, token, &[]).await
}

pub async fn register_bridge_that_offers(
    host: &acpc_e2e::hosted_support::HostedHost,
    token: &str,
    capabilities: &[&str],
) -> anyhow::Result<(BridgeSocket, Uuid)> {
    let more = match capabilities {
        [] => json!({}),
        offered => json!({"capabilities":offered}),
    };
    register_bridge_with(host, token, &more).await
}

pub async fn register_bridge_with(
    host: &acpc_e2e::hosted_support::HostedHost,
    token: &str,
    more: &Value,
) -> anyhow::Result<(BridgeSocket, Uuid)> {
    let id = Uuid::new_v4();
    let mut bridge = BridgeSocket::connect(host, token).await?;
    let mut registration = json!({
        "type":"register",
        "id":id,
        "title":"Bridged work",
        "harness":"local",
        "cwd":"/work",
    });
    for (key, value) in more.as_object().into_iter().flatten() {
        registration[key] = value.clone();
    }
    bridge.send_json(&registration).await?;
    let registered = bridge.next_message().await?;
    ensure!(registered["type"] == "registered", "{registered}");
    Ok((bridge, id))
}
