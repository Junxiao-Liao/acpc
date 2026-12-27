use super::hosted_bridge_push_and_projects::agent_update_event;
use super::support::*;
use acpc_e2e::hosted_support::HostedHost;

async fn listed(host: &HostedHost, token: &str) -> anyhow::Result<Vec<Uuid>> {
    let (status, works) = host
        .api_json(Method::GET, "/api/works", token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{works}");
    works
        .as_array()
        .context("works")?
        .iter()
        .map(|work| Ok(serde_json::from_value(work["id"].clone())?))
        .collect()
}

#[tokio::test]
async fn the_work_with_the_newest_activity_comes_first() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let (host, token) = HostedHost::start_and_login(root.path()).await?;
    let (mut older, older_id) = register_bridge(&host, &token).await?;
    sleep(Duration::from_millis(20)).await;
    let (_newer, newer_id) = register_bridge(&host, &token).await?;
    ensure!(listed(&host, &token).await? == [newer_id, older_id]);

    sleep(Duration::from_millis(20)).await;
    older
        .send_json(&agent_update_event(older_id, 1, "still at work"))
        .await?;
    let deadline = Instant::now() + DEADLINE;
    while listed(&host, &token).await? != [older_id, newer_id] {
        ensure!(Instant::now() < deadline, "the active work stayed below");
        sleep(Duration::from_millis(50)).await;
    }
    Ok(())
}
