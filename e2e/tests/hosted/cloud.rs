use std::time::Duration;

use acpc_e2e::hosted_support::{
    EMAIL, HostedFixture, HostedHost, SECOND_EMAIL, cloud_enabled, native_auth,
};
use anyhow::{Context, ensure};
use reqwest::StatusCode;
use serde_json::{Value, json};
use tempfile::TempDir;

const PROJECTS: &str = "/api/cloud/projects";
const CHATS: &str = "/api/cloud/chats";
const CHANGES: &str = "/api/cloud/catalog/changes";
const ZERO_UUID: &str = "00000000-0000-0000-0000-000000000000";

async fn boot_cloud(root: &TempDir) -> anyhow::Result<(HostedFixture, HostedHost)> {
    let fixture = HostedFixture::cloud(root.path()).await?;
    let host = fixture.start().await?;
    Ok((fixture, host))
}

async fn authed(
    host: &HostedHost,
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> anyhow::Result<acpc_e2e::hosted_support::RawResponse> {
    let bearer = format!("Bearer {token}");
    host.raw_request(method, path, &[("Authorization", bearer.as_str())], body)
        .await
}

async fn create_project(host: &HostedHost, token: &str, body: Value) -> anyhow::Result<Value> {
    let response = authed(host, "POST", PROJECTS, token, Some(&body)).await?;
    ensure!(
        response.status == StatusCode::CREATED,
        "project creation rejected with {}",
        response.status
    );
    response.body.context("missing project record")
}

async fn create_chat(host: &HostedHost, token: &str, body: Value) -> anyhow::Result<Value> {
    let response = authed(host, "POST", CHATS, token, Some(&body)).await?;
    ensure!(
        response.status == StatusCode::CREATED,
        "chat creation rejected with {}",
        response.status
    );
    response.body.context("missing chat record")
}

async fn assert_catalog(
    host: &HostedHost,
    token: &str,
    project: &Value,
    chat: &Value,
) -> anyhow::Result<()> {
    let projects = authed(host, "GET", PROJECTS, token, None).await?;
    assert_eq!(projects.status, StatusCode::OK);
    assert_eq!(projects.body, Some(json!([project.clone()])));
    let chats = authed(host, "GET", CHATS, token, None).await?;
    assert_eq!(chats.status, StatusCode::OK);
    assert_eq!(chats.body, Some(json!([chat.clone()])));
    Ok(())
}

fn sort_key(item: &Value) -> (i64, String) {
    (
        item["created_at_ms"].as_i64().unwrap_or(0),
        item["id"].as_str().unwrap_or("").to_owned(),
    )
}

fn ordered(expected: &[Value]) -> Vec<Value> {
    let mut ordered = expected.to_vec();
    ordered.sort_by_key(sort_key);
    ordered.reverse();
    ordered
}

fn catalog_subset(ordered: &[Value], created_at_ms: i64, id: &str) -> Vec<Value> {
    ordered
        .iter()
        .filter(|item| {
            let (ms, item_id) = sort_key(item);
            ms < created_at_ms || (ms == created_at_ms && item_id.as_str() < id)
        })
        .cloned()
        .collect()
}

async fn catalog_pages(
    host: &HostedHost,
    path: &str,
    token: &str,
    expected: &[Value],
) -> anyhow::Result<()> {
    let ordered = ordered(expected);
    let full = authed(host, "GET", path, token, None).await?;
    assert_eq!(full.status, StatusCode::OK);
    assert_eq!(
        full.body,
        Some(json!(ordered.clone())),
        "full catalog mismatch"
    );
    let mut cursor: Option<(i64, String)> = None;
    for index in 0..=ordered.len() {
        let page_path = match &cursor {
            None => format!("{path}?limit=1"),
            Some((ms, id)) => format!("{path}?limit=1&before={ms}:{id}"),
        };
        let page = authed(host, "GET", &page_path, token, None).await?;
        assert_eq!(page.status, StatusCode::OK);
        let expected_page: Vec<Value> = ordered.iter().skip(index).take(1).cloned().collect();
        assert_eq!(
            page.body,
            Some(json!(expected_page)),
            "catalog page {index} mismatch"
        );
        if let Some(last) = expected_page.last() {
            cursor = Some(sort_key(last));
        }
    }
    Ok(())
}

#[tokio::test]
async fn cloud_projects_and_chats_crud_and_isolation() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot_cloud(&root).await?;
    let anonymous = host.raw_request("GET", PROJECTS, &[], None).await?;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    let first = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let second = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let instructions = "First line\nSecond line";
    let project = create_project(
        &host,
        &first,
        json!({"title":" First project ","instructions":instructions}),
    )
    .await?;
    assert_eq!(project["title"], json!("First project"));
    assert_eq!(project["instructions"], json!(instructions));
    let chat = create_chat(
        &host,
        &first,
        json!({"title":"linked chat","project_id":project["id"]}),
    )
    .await?;
    assert_eq!(chat["project_id"], project["id"]);
    let second_projects = authed(&host, "GET", PROJECTS, &second, None).await?;
    assert_eq!(
        (second_projects.status, second_projects.body),
        (StatusCode::OK, Some(json!([])))
    );
    let second_chats = authed(&host, "GET", CHATS, &second, None).await?;
    assert_eq!(
        (second_chats.status, second_chats.body),
        (StatusCode::OK, Some(json!([])))
    );
    let second_project = create_project(&host, &second, json!({"title":"Second project"})).await?;
    let second_chat = create_chat(&host, &second, json!({"title":"standalone chat"})).await?;
    assert_eq!(second_chat["project_id"], Value::Null);
    let foreign = authed(
        &host,
        "POST",
        CHATS,
        &second,
        Some(&json!({"title":"foreign","project_id":project["id"]})),
    )
    .await?;
    assert_eq!(foreign.status, StatusCode::NOT_FOUND);
    assert_eq!(
        foreign.body,
        Some(Value::String("cloud project not found".into()))
    );
    let missing = authed(
        &host,
        "POST",
        CHATS,
        &second,
        Some(&json!({"title":"unknown","project_id":ZERO_UUID})),
    )
    .await?;
    assert_eq!(missing.status, StatusCode::NOT_FOUND);
    assert_eq!(
        missing.body,
        Some(Value::String("cloud project not found".into()))
    );
    let secret = authed(
        &host,
        "POST",
        CHATS,
        &second,
        Some(&json!({"title":"secret","kind":"secret"})),
    )
    .await?;
    assert_eq!(secret.status, StatusCode::BAD_REQUEST);
    let spoofed = authed(
        &host,
        "POST",
        PROJECTS,
        &second,
        Some(&json!({"title":"spoofed","owner":EMAIL})),
    )
    .await?;
    assert_eq!(spoofed.status, StatusCode::BAD_REQUEST);
    assert_catalog(&host, &first, &project, &chat).await?;
    assert_catalog(&host, &second, &second_project, &second_chat).await?;
    Ok(())
}

#[tokio::test]
async fn cloud_catalog_pagination() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot_cloud(&root).await?;
    let first = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let second = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let mut first_projects = Vec::new();
    let mut first_chats = Vec::new();
    let project = create_project(&host, &first, json!({"title":"First project"})).await?;
    first_projects.push(project);
    let chat = create_chat(&host, &first, json!({"title":"first chat"})).await?;
    first_chats.push(chat);
    for index in 0..2 {
        let extra_project = create_project(
            &host,
            &first,
            json!({"title":format!("extra project {index}")}),
        )
        .await?;
        first_projects.push(extra_project);
        let extra_chat = create_chat(
            &host,
            &first,
            json!({"title":format!("extra chat {index}")}),
        )
        .await?;
        first_chats.push(extra_chat);
    }
    let second_project = create_project(&host, &second, json!({"title":"Second project"})).await?;
    let second_chat = create_chat(&host, &second, json!({"title":"standalone chat"})).await?;
    catalog_pages(&host, PROJECTS, &first, &first_projects).await?;
    catalog_pages(&host, CHATS, &first, &first_chats).await?;
    for path in [PROJECTS, CHATS] {
        for suffix in [
            "?limit=0",
            "?limit=101",
            "?limit=oops",
            &format!("?before=-1:{ZERO_UUID}"),
            "?before=0:nope",
        ] {
            let page = authed(&host, "GET", &format!("{path}{suffix}"), &first, None).await?;
            assert_eq!(page.status, StatusCode::BAD_REQUEST, "{path}{suffix}");
            assert_eq!(
                page.body,
                Some(Value::String("invalid catalog page".into())),
                "{path}{suffix}"
            );
        }
        let anonymous = host
            .raw_request("GET", &format!("{path}?limit=oops"), &[], None)
            .await?;
        assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    }
    let ordered_projects = ordered(&first_projects);
    let (ms, id) = sort_key(&second_project);
    let cursor = format!("{PROJECTS}?limit=100&before={ms}:{id}");
    let subset = authed(&host, "GET", &cursor, &first, None).await?;
    assert_eq!(subset.status, StatusCode::OK);
    assert_eq!(
        subset.body,
        Some(json!(catalog_subset(&ordered_projects, ms, &id)))
    );
    let ordered_chats = ordered(&first_chats);
    let (ms, id) = sort_key(&second_chat);
    let cursor = format!("{CHATS}?limit=100&before={ms}:{id}");
    let subset = authed(&host, "GET", &cursor, &first, None).await?;
    assert_eq!(subset.status, StatusCode::OK);
    assert_eq!(
        subset.body,
        Some(json!(catalog_subset(&ordered_chats, ms, &id)))
    );
    Ok(())
}

#[tokio::test]
async fn cloud_catalog_changes_feed() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot_cloud(&root).await?;
    let first = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let second = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let anonymous = host.raw_request("GET", CHANGES, &[], None).await?;
    assert_eq!(anonymous.status, StatusCode::UNAUTHORIZED);
    let bearer = format!("Bearer {first}");
    let invalid_origin = host
        .raw_request(
            "GET",
            CHANGES,
            &[
                ("Authorization", bearer.as_str()),
                ("Origin", "https://invalid.test"),
            ],
            None,
        )
        .await?;
    assert_eq!(invalid_origin.status, StatusCode::FORBIDDEN);
    let first_bearer = format!("Bearer {first}");
    let second_bearer = format!("Bearer {second}");
    let mut first_feed = host
        .open_event_feed(CHANGES, &[("Authorization", first_bearer.as_str())])
        .await?;
    let mut second_feed = host
        .open_event_feed(CHANGES, &[("Authorization", second_bearer.as_str())])
        .await?;
    first_feed.expect_event("catalog_changed", "{}").await?;
    second_feed.expect_event("catalog_changed", "{}").await?;
    create_project(&host, &first, json!({"title":"streamed project"})).await?;
    first_feed.expect_event("catalog_changed", "{}").await?;
    create_chat(&host, &first, json!({"title":"streamed chat"})).await?;
    first_feed.expect_event("catalog_changed", "{}").await?;
    let failed = authed(&host, "POST", PROJECTS, &second, Some(&json!({"title":""}))).await?;
    assert_eq!(failed.status, StatusCode::BAD_REQUEST);
    second_feed.expect_idle(Duration::from_millis(250)).await?;
    create_project(&host, &second, json!({"title":"second streamed project"})).await?;
    second_feed.expect_event("catalog_changed", "{}").await?;
    first_feed.expect_idle(Duration::from_millis(250)).await?;
    let logout = authed(&host, "POST", "/api/auth/logout", &second, None).await?;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    second_feed.expect_closed().await?;
    let logout = authed(&host, "POST", "/api/auth/logout", &first, None).await?;
    assert_eq!(logout.status, StatusCode::NO_CONTENT);
    first_feed.expect_closed().await?;
    Ok(())
}

#[tokio::test]
async fn cloud_catalog_persists_across_restart() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let (mut fixture, host) = boot_cloud(&root).await?;
    let first = native_auth(&host, &mut fixture.smtp, EMAIL).await?;
    let second = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let mut first_projects = Vec::new();
    let mut first_chats = Vec::new();
    let project = create_project(
        &host,
        &first,
        json!({"title":"First project","instructions":"First line\nSecond line"}),
    )
    .await?;
    let chat = create_chat(
        &host,
        &first,
        json!({"title":"linked chat","project_id":project["id"]}),
    )
    .await?;
    first_projects.push(project);
    first_chats.push(chat);
    let extra_project = create_project(&host, &first, json!({"title":"extra project"})).await?;
    first_projects.push(extra_project);
    let extra_chat = create_chat(&host, &first, json!({"title":"extra chat"})).await?;
    first_chats.push(extra_chat);
    let mut second_projects = Vec::new();
    let mut second_chats = Vec::new();
    second_projects.push(create_project(&host, &second, json!({"title":"Second project"})).await?);
    second_chats.push(create_chat(&host, &second, json!({"title":"standalone chat"})).await?);
    host.stop().await?;
    assert!(root.path().join("cloud.sqlite3").is_file());
    let mut stray_events = Vec::new();
    let mut pending = vec![root.path().to_path_buf()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(directory)? {
            let path = entry?.path();
            if path.is_dir() {
                pending.push(path);
            } else if path
                .file_name()
                .is_some_and(|name| name == "events.sqlite3")
            {
                stray_events.push(path);
            }
        }
    }
    assert!(
        stray_events.is_empty(),
        "unexpected events databases: {stray_events:?}"
    );
    let host = fixture.start().await?;
    let bearer = format!("Bearer {first}");
    let session = host
        .raw_request(
            "GET",
            "/api/auth/session",
            &[("Authorization", bearer.as_str())],
            None,
        )
        .await?;
    assert_eq!(session.status, StatusCode::OK);
    let second = native_auth(&host, &mut fixture.smtp, SECOND_EMAIL).await?;
    let reconnected_bearer = format!("Bearer {first}");
    let mut reconnected = host
        .open_event_feed(CHANGES, &[("Authorization", reconnected_bearer.as_str())])
        .await?;
    reconnected.expect_event("catalog_changed", "{}").await?;
    drop(reconnected);
    catalog_pages(&host, PROJECTS, &first, &first_projects).await?;
    catalog_pages(&host, CHATS, &first, &first_chats).await?;
    catalog_pages(&host, PROJECTS, &second, &second_projects).await?;
    catalog_pages(&host, CHATS, &second, &second_chats).await?;
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn a_catalog_folder_that_others_can_read_comes_with_the_command_that_closes_it()
-> anyhow::Result<()> {
    use std::os::unix::fs::PermissionsExt;

    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let fixture = HostedFixture::cloud(root.path()).await?;
    std::fs::set_permissions(root.path(), std::fs::Permissions::from_mode(0o755))?;
    let output = fixture.run_to_end(&[]).await?;
    let problem = String::from_utf8_lossy(&output.stderr);
    assert!(!output.status.success(), "{problem}");
    let command = format!("chmod 700 {}", root.path().display());
    assert!(problem.contains(&command), "{problem}");
    Ok(())
}
