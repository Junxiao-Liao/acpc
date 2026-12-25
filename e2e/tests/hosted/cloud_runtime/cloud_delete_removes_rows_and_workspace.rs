use super::support::*;

const CHAT_TABLES: [(&str, &str); 11] = [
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
];
const PROJECT_TABLES: [(&str, &str); 3] = [
    ("chat_projects", "id"),
    ("project_defaults", "project_id"),
    ("project_files", "project_id"),
];

fn set_mode(path: &std::path::Path, mode: u32) {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode))
            .expect("workspace permissions");
    }
    #[cfg(not(unix))]
    {
        let _ = (path, mode);
    }
}

async fn boot_workspace_cloud()
-> anyhow::Result<(TempDir, CloudFixture, CloudHost, String, PathBuf)> {
    let directory = tempfile::tempdir()?;
    let runtime_dir = directory.path().join("runtime");
    let runtime = write_runtime_fixture(&runtime_dir, false, false)?;
    let workspace_root = directory.path().join("workspaces");
    std::fs::create_dir_all(&workspace_root)?;
    set_mode(&workspace_root, 0o700);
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
    for (table, column) in CHAT_TABLES {
        assert_eq!(
            count_owner_row(database, table, column, owner, chat).await?,
            0,
            "cloud chat deletion left rows in {table}"
        );
    }
    Ok(())
}

async fn assert_chat_rows_present(
    database: &std::path::Path,
    owner: &str,
    chat: &str,
) -> anyhow::Result<()> {
    for (table, column) in CHAT_TABLES {
        assert!(
            count_owner_row(database, table, column, owner, chat).await? >= 1,
            "cloud chat probe row missing from {table}"
        );
    }
    Ok(())
}

async fn assert_project_rows_deleted(
    database: &std::path::Path,
    owner: &str,
    project: &str,
) -> anyhow::Result<()> {
    for (table, column) in PROJECT_TABLES {
        assert_eq!(
            count_owner_row(database, table, column, owner, project).await?,
            0,
            "cloud project deletion left rows in {table}"
        );
    }
    Ok(())
}

async fn assert_project_rows_present(
    database: &std::path::Path,
    owner: &str,
    project: &str,
) -> anyhow::Result<()> {
    for (table, column) in PROJECT_TABLES {
        assert!(
            count_owner_row(database, table, column, owner, project).await? >= 1,
            "cloud project probe row missing from {table}"
        );
    }
    Ok(())
}

async fn seed_probe_rows(
    database: &std::path::Path,
    owner: &str,
    chat: &str,
    project: &str,
) -> anyhow::Result<()> {
    let connection = connect_cloud_database(database).await?;
    connection
        .execute_batch(&format!(concat!(
            "INSERT INTO chat_events (owner, chat_id, seq, payload) ",
            "VALUES ('{owner}', '{chat}', 900, '{{}}');",
            "INSERT INTO chat_settings (owner, chat_id, active_harness, active_model) ",
            "VALUES ('{owner}', '{chat}', 'probe-harness', 'probe-model');",
            "INSERT INTO chat_turn_index (owner, chat_id, turn_id, start_seq, end_seq, ",
            "answer_seq, harness, model, native_session_id, index_version) ",
            "VALUES ('{owner}', '{chat}', 'probe-turn', 1, 1, 1, 'probe-harness', ",
            "'probe-model', 'probe-native', 1);",
            "INSERT INTO chat_turn_index_state (owner, chat_id, head, index_hash, index_version) ",
            "VALUES ('{owner}', '{chat}', 1, 'probe-hash', 1);",
            "INSERT INTO chat_turn_bindings (owner, chat_id, seq, harness, model, ",
            "native_session_id) VALUES ('{owner}', '{chat}', 1, 'probe-harness', ",
            "'probe-model', 'probe-native');",
            "INSERT INTO chat_switch_bindings (owner, chat_id, harness, model, ",
            "native_session_id, updated_at_ms) VALUES ('{owner}', '{chat}', 'probe-harness', ",
            "'probe-model', 'probe-native', 1);",
            "INSERT INTO chat_context_summaries (owner, chat_id, covered_seq, harness, model, ",
            "revision_hash, content_revision_hash, budget_profile_hash, budget_context_tokens, ",
            "budget_reserve_tokens, summary_version, summary, updated_at_ms) VALUES ('{owner}', ",
            "'{chat}', 1, 'probe-harness', 'probe-model', 'probe-revision', 'probe-content', ",
            "'probe-budget', 1, 1, 1, 'probe summary', 1);",
            "INSERT INTO chat_prompt_attempts (owner, chat_id, request_id, payload_hash, ",
            "status, turn_id, text, head, error, created_at_ms, updated_at_ms) VALUES ",
            "('{owner}', '{chat}', 'probe-attempt', 'probe-payload', 'completed', 'probe-turn', ",
            "'probe text', 1, NULL, 1, 1);",
            "INSERT INTO chat_creation_requests (owner, request_id, chat_id) ",
            "VALUES ('{owner}', 'probe-create', '{chat}');",
            "INSERT INTO chat_control_preferences (owner, chat_id, effort) ",
            "VALUES ('{owner}', '{chat}', 'medium');",
            "INSERT INTO project_defaults (owner, project_id, default_harness, default_model) ",
            "VALUES ('{owner}', '{project}', 'probe-harness', 'probe-model');",
            "INSERT INTO project_files (owner, project_id, id, name, content, created_at_ms) ",
            "VALUES ('{owner}', '{project}', 'probe-file', 'probe.md', 'probe content', 1);"
        ), owner = owner, chat = chat, project = project))
        .await?;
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

async fn create_project_with_file(host: &CloudHost, token: &str) -> anyhow::Result<String> {
    let project = create_project(
        host,
        token,
        json!({"title":"deletion project","instructions":"delete cleanly"}),
    )
    .await?;
    let project_id = id_text(&project)?;
    let (file_status, file_body) = host
        .api_json(
            Method::POST,
            &format!("/api/cloud/projects/{project_id}/files"),
            token,
            Some(&json!({"name":"notes.md","content":"deletion probe"})),
        )
        .await?;
    assert_eq!(
        (file_status, file_body["name"].as_str()),
        (StatusCode::CREATED, Some("notes.md"))
    );
    Ok(project_id)
}

#[tokio::test]
async fn cloud_delete_chat_and_project_remove_rows_catalog_entries_and_workspace_artifacts()
-> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let (directory, mut fixture, host, token, workspace_root) = boot_workspace_cloud().await?;
    let foreign = native_login(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let project_id = create_project_with_file(&host, &token).await?;
    let chat = create_chat(
        &host,
        &token,
        json!({"title":"deletion chat","project_id":project_id.clone()}),
    )
    .await?;
    let chat_id = id_text(&chat)?;
    let mount = workspace_root.join(&chat_id);
    std::fs::create_dir_all(&mount)?;
    set_mode(&mount, 0o700);
    std::fs::write(mount.join("sentinel.txt"), "delete me")?;
    let lock = workspace_root.join(format!("{chat_id}.lock"));
    std::fs::write(&lock, "workspace lease")?;
    set_mode(&lock, 0o600);
    assert!(mount.exists() && lock.exists());
    let database = directory.path().join("cloud.sqlite3");
    seed_probe_rows(&database, EMAIL, &chat_id, &project_id).await?;
    assert_chat_rows_present(&database, EMAIL, &chat_id).await?;
    assert_project_rows_present(&database, EMAIL, &project_id).await?;

    let foreign_chat_delete = host
        .api_json(
            Method::DELETE,
            &format!("/api/cloud/chats/{chat_id}"),
            &foreign,
            None,
        )
        .await?;
    assert_eq!(foreign_chat_delete.0, StatusCode::NOT_FOUND);
    assert_chat_rows_present(&database, EMAIL, &chat_id).await?;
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
    assert_project_rows_present(&database, EMAIL, &project_id).await?;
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

#[tokio::test]
async fn cloud_host_startup_sweeps_orphaned_workspace_artifacts_without_touching_live_chats()
-> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let (directory, fixture, host, token, workspace_root) = boot_workspace_cloud().await?;
    let chat = create_chat(&host, &token, json!({"title":"sweep survivor"})).await?;
    let chat_id = id_text(&chat)?;
    let live_mount = workspace_root.join(&chat_id);
    std::fs::create_dir_all(&live_mount)?;
    std::fs::write(live_mount.join("sentinel.txt"), "keep me")?;
    let live_lock = workspace_root.join(format!("{chat_id}.lock"));
    std::fs::write(&live_lock, "workspace lease")?;
    let orphan_id = Uuid::new_v4().to_string();
    let orphan_mount = workspace_root.join(&orphan_id);
    std::fs::create_dir_all(&orphan_mount)?;
    std::fs::write(orphan_mount.join("sentinel.txt"), "sweep me")?;
    let orphan_lock = workspace_root.join(format!("{orphan_id}.lock"));
    std::fs::write(&orphan_lock, "orphaned workspace lease")?;
    host.stop().await?;

    let runtime = directory.path().join("runtime").join("runtime.json");
    let restarted = fixture.start(&runtime).await?;
    wait_paths_removed(&[orphan_mount, orphan_lock]).await?;
    assert!(
        live_mount.join("sentinel.txt").exists() && live_lock.exists(),
        "startup sweep removed artifacts for a live cloud chat"
    );
    restarted.stop().await?;
    Ok(())
}
