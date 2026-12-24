use super::support::*;

fn make_workspace_private(path: &std::path::Path) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o700))
            .expect("workspace root permissions");
    }
    #[cfg(not(unix))]
    {
        let _ = path;
    }
}

async fn boot_workspace_cloud() -> anyhow::Result<(
    TempDir,
    CloudFixture,
    CloudHost,
    String,
    PathBuf,
)> {
    let directory = tempfile::tempdir()?;
    let runtime_dir = directory.path().join("runtime");
    let runtime = write_runtime_fixture(&runtime_dir, false, false)?;
    let workspace_root = directory.path().join("workspaces");
    std::fs::create_dir_all(&workspace_root)?;
    make_workspace_private(&workspace_root);
    let workspace_root = workspace_root.canonicalize()?;
    let mut config: Value = serde_json::from_slice(&std::fs::read(&runtime)?)?;
    config["workspace_root"] = json!(workspace_root.display().to_string());
    std::fs::write(&runtime, serde_json::to_vec(&config)?)?;
    let mut fixture = CloudFixture::open(directory.path()).await?;
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    Ok((directory, fixture, host, token, workspace_root))
}

async fn count_owner_row(
    database: &std::path::Path,
    table: &str,
    column: &str,
    owner: &str,
    id: &str,
) -> anyhow::Result<i64> {
    let connection = connect_cloud_database(database).await?;
    let mut rows = connection
        .query(
            format!("SELECT COUNT(*) FROM {table} WHERE owner = ?1 AND {column} = ?2"),
            vec![
                turso::Value::Text(owner.to_owned()),
                turso::Value::Text(id.to_owned()),
            ],
        )
        .await?;
    let row = rows.next().await?.expect("count row");
    Ok(row.get(0)?)
}

async fn assert_chat_rows_deleted(
    database: &std::path::Path,
    owner: &str,
    chat: &str,
) -> anyhow::Result<()> {
    for (table, column) in [
        ("chats", "id"),
        ("chat_events", "chat_id"),
        ("chat_settings", "chat_id"),
        ("chat_turn_index", "chat_id"),
        ("chat_turn_index_state", "chat_id"),
        ("chat_turn_bindings", "chat_id"),
        ("chat_switch_bindings", "chat_id"),
        ("chat_context_summaries", "chat_id"),
        ("chat_prompt_attempts", "chat_id"),
        ("chat_creation_requests", "chat_id"),
        ("chat_control_preferences", "chat_id"),
    ] {
        assert_eq!(
            count_owner_row(database, table, column, owner, chat).await?,
            0,
            "cloud chat deletion left rows in {table}"
        );
    }
    Ok(())
}

async fn assert_project_rows_deleted(
    database: &std::path::Path,
    owner: &str,
    project: &str,
) -> anyhow::Result<()> {
    for (table, column) in [
        ("chat_projects", "id"),
        ("project_defaults", "project_id"),
        ("project_files", "project_id"),
    ] {
        assert_eq!(
            count_owner_row(database, table, column, owner, project).await?,
            0,
            "cloud project deletion left rows in {table}"
        );
    }
    Ok(())
}

async fn wait_paths_removed(paths: &[PathBuf]) -> anyhow::Result<()> {
    timeout(Duration::from_secs(5), async {
        loop {
            if paths.iter().all(|path| !path.exists()) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(40)).await;
        }
    })
    .await
    .context("workspace artifacts were not removed")
}

#[tokio::test]
async fn cloud_delete_chat_and_project_remove_rows_catalog_entries_and_workspace_artifacts() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let (directory, mut fixture, host, token, workspace_root) = boot_workspace_cloud().await?;
    let foreign = native_login(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let project = create_project(
        &host,
        &token,
        json!({"title":"deletion project","instructions":"delete cleanly"}),
    )
    .await?;
    let project_id = id_text(&project)?;
    let (file_status, file_body) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/projects/{project_id}/files"),
            &token,
            Some(&json!({"name":"notes.md","content":"deletion probe"})),
        )
        .await?;
    assert_eq!(
        (file_status, file_body["name"].as_str()),
        (StatusCode::CREATED, Some("notes.md"))
    );
    let chat = create_chat(
        &host,
        &token,
        json!({"title":"deletion chat","project_id":project_id.clone()}),
    )
    .await?;
    let chat_id = id_text(&chat)?;
    let mount = workspace_root.join(&chat_id);
    std::fs::create_dir_all(&mount)?;
    std::fs::write(mount.join("sentinel.txt"), "delete me")?;
    let lock = workspace_root.join(format!("{chat_id}.lock"));
    std::fs::write(&lock, "workspace lease")?;
    assert!(mount.exists() && lock.exists());

    let foreign_chat_delete = host
        .api_json(
            Method::DELETE,
            &format!("/api/cloud/chats/{chat_id}"),
            &foreign,
            None,
        )
        .await?;
    assert_eq!(foreign_chat_delete.0, StatusCode::NOT_FOUND);
    let deleted = host
        .api_json(
            Method::DELETE,
            &format!("/api/cloud/chats/{chat_id}"),
            &token,
            None,
        )
        .await?;
    assert_eq!(
        deleted.0,
        StatusCode::NO_CONTENT,
        "chat delete: {deleted:?}"
    );
    wait_paths_removed(&[mount, lock]).await?;
    let database = directory.path().join("cloud.sqlite3");
    assert_chat_rows_deleted(&database, EMAIL, &chat_id).await?;
    let (chats_status, chats) = host
        .api_json(Method::GET, "/api/cloud/chats", &token, None)
        .await?;
    assert_eq!(chats_status, StatusCode::OK);
    assert!(
        !chats
            .as_array()
            .expect("chat catalog")
            .iter()
            .any(|row| row["id"].as_str() == Some(chat_id.as_str())),
        "deleted cloud chat remained listed: {chats:?}"
    );

    let foreign_project_delete = host
        .api_json(
            Method::DELETE,
            &format!("/api/cloud/projects/{project_id}"),
            &foreign,
            None,
        )
        .await?;
    assert_eq!(foreign_project_delete.0, StatusCode::NOT_FOUND);
    let deleted_project = host
        .api_json(
            Method::DELETE,
            &format!("/api/cloud/projects/{project_id}"),
            &token,
            None,
        )
        .await?;
    assert_eq!(
        deleted_project.0,
        StatusCode::NO_CONTENT,
        "project delete: {deleted_project:?}"
    );
    assert_project_rows_deleted(&database, EMAIL, &project_id).await?;
    let (projects_status, projects) = host
        .api_json(Method::GET, "/api/cloud/projects", &token, None)
        .await?;
    assert_eq!(projects_status, StatusCode::OK);
    assert!(
        !projects
            .as_array()
            .expect("project catalog")
            .iter()
            .any(|row| row["id"].as_str() == Some(project_id.as_str())),
        "deleted cloud project remained listed: {projects:?}"
    );
    host.stop().await?;
    Ok(())
}
