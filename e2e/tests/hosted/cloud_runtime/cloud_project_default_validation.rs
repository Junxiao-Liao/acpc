use super::support::*;

#[tokio::test]
async fn cloud_project_default_validation() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = &boot.token;
    let (status, invalid_project) = host
        .api_json(
            Method::POST,
            "/api/cloud/projects",
            token,
            Some(&json!({"title":"invalid defaults","default_harness":"alpha","default_model":"beta-deep"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {invalid_project}");
    let (status, project) = host
        .api_json(
            Method::POST,
            "/api/cloud/projects",
            token,
            Some(&json!({"title":"validation project"})),
        )
        .await?;
    ensure!(status == StatusCode::CREATED, "{status} {project}");
    let project_id = id_text(&project)?;
    let (status, invalid_patch) = host
        .api_json(
            Method::PATCH,
            &format!("/api/cloud/projects/{project_id}"),
            token,
            Some(&json!({"default_model":"beta-deep"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {invalid_patch}");
    let (status, response) = host
        .api_json(
            Method::PATCH,
            &format!("/api/cloud/projects/{project_id}"),
            token,
            Some(&json!({"default_model":"alpha-fast"})),
        )
        .await?;
    ensure!(
        status == StatusCode::OK && response.get("default_model") == Some(&json!("alpha-fast")),
        "{status} {response}"
    );
    let (status, response) = host
        .api_json(
            Method::PATCH,
            &format!("/api/cloud/projects/{project_id}"),
            token,
            Some(&json!({"default_harness":"beta"})),
        )
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {response}");
    let (status, projects) = host
        .api_json(Method::GET, "/api/cloud/projects", token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {projects}");
    let unchanged = projects
        .as_array()
        .and_then(|items| {
            items
                .iter()
                .find(|item| item.get("id") == Some(&json!(project_id)))
        })
        .context("validation project missing")?;
    ensure!(
        unchanged.get("default_harness").is_none_or(Value::is_null),
        "conflicting PATCH changed default harness: {unchanged}"
    );
    Ok(())
}
