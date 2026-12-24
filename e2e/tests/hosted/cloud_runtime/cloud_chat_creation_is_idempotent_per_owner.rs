use super::support::*;

#[tokio::test]
async fn cloud_chat_creation_is_idempotent_per_owner() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let mut boot = boot_cloud(true, false).await?;
    let host = &boot.host;
    let token = boot.token.clone();
    let project = create_project(host, &token, json!({"title":"main project"})).await?;
    let project_id = id_text(&project)?;
    let requested = Uuid::new_v4().to_string();
    let create_body = json!({"id":requested,"title":"idempotent chat","project_id":project_id});
    let first = create_chat(host, &token, create_body.clone()).await?;
    ensure!(first.get("id") != Some(&json!(requested)), "{first}");
    let retry = create_chat(host, &token, create_body.clone()).await?;
    ensure!(retry.get("id") == first.get("id"), "{retry} != {first}");
    let mut mismatched = create_body.clone();
    mismatched["title"] = json!("different title");
    let (status, response) = host
        .api_json(Method::POST, "/api/cloud/chats", &token, Some(&mismatched))
        .await?;
    ensure!(status == StatusCode::CONFLICT, "{status} {response}");
    let foreign_token = native_login(host, &mut boot.fixture.smtp, SECOND_EMAIL).await?;
    let foreign_project =
        create_project(host, &foreign_token, json!({"title":"foreign project"})).await?;
    let foreign_create = json!({
        "id":requested,
        "title":"idempotent chat",
        "project_id":id_text(&foreign_project)?,
    });
    let foreign_first = create_chat(host, &foreign_token, foreign_create.clone()).await?;
    ensure!(
        foreign_first.get("id") != Some(&json!(requested))
            && foreign_first.get("id") != first.get("id"),
        "{foreign_first}"
    );
    let foreign_retry = create_chat(host, &foreign_token, foreign_create).await?;
    ensure!(
        foreign_retry.get("id") == foreign_first.get("id"),
        "{foreign_retry} != {foreign_first}"
    );
    let first_id = id_text(&first)?;
    let (status, chats) = host
        .api_json(Method::GET, "/api/cloud/chats", &token, None)
        .await?;
    ensure!(status == StatusCode::OK, "{status} {chats}");
    let matches = chats
        .as_array()
        .map(|items| {
            items
                .iter()
                .filter(|item| item.get("id") == Some(&json!(first_id)))
                .count()
        })
        .unwrap_or(0);
    ensure!(matches == 1, "duplicate idempotent chat in {chats}");
    Ok(())
}
