use super::hosted_bridge_push_and_projects::authed;
use super::support::*;
use acpc_e2e::hosted_support::HostedHost;

pub async fn create_project_with_defaults(
    host: &HostedHost,
    token: &str,
) -> anyhow::Result<String> {
    let project = authed(
        host,
        token,
        "POST",
        "/api/cloud/projects",
        Some(&json!({
            "title":"Architecture",
            "instructions":"Be concise",
            "default_harness":"lh",
            "default_model":"model-alpha",
        })),
    )
    .await?;
    ensure!(
        project.status == StatusCode::CREATED
            && project
                .body
                .as_ref()
                .is_some_and(|body| body["default_harness"] == "lh"),
        "project creation failed: {} {:?}",
        project.status,
        project.body
    );
    let project = project.body.context("missing project record")?;
    let pid = project["id"]
        .as_str()
        .context("missing project id")?
        .to_owned();

    let updated = authed(
        host,
        token,
        "PATCH",
        &format!("/api/cloud/projects/{pid}"),
        Some(&json!({
            "instructions":"Updated guidance",
            "default_harness":"codex",
            "default_model":"model-beta",
        })),
    )
    .await?;
    ensure!(
        updated.status == StatusCode::OK
            && updated
                .body
                .as_ref()
                .is_some_and(|body| body["default_harness"] == "codex"),
        "project update failed: {} {:?}",
        updated.status,
        updated.body
    );

    Ok(pid)
}

pub async fn assert_project_file_round_trip(
    host: &HostedHost,
    token: &str,
    pid: &str,
) -> anyhow::Result<()> {
    let added_file = authed(
        host,
        token,
        "POST",
        &format!("/api/cloud/projects/{pid}/files"),
        Some(&json!({"name":"notes.md","content":"# Design Notes\nKeep modules small."})),
    )
    .await?;
    ensure!(
        added_file.status == StatusCode::CREATED
            && added_file
                .body
                .as_ref()
                .is_some_and(|body| body["name"] == "notes.md"),
        "project file creation failed: {} {:?}",
        added_file.status,
        added_file.body
    );
    let files = authed(
        host,
        token,
        "GET",
        &format!("/api/cloud/projects/{pid}/files"),
        None,
    )
    .await?;
    ensure!(
        files.status == StatusCode::OK
            && files
                .body
                .as_ref()
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.len() == 1),
        "project files mismatch: {} {:?}",
        files.status,
        files.body
    );

    Ok(())
}

pub async fn assert_project_chat_refuses_switch_without_runtime(
    host: &HostedHost,
    token: &str,
    pid: &str,
) -> anyhow::Result<()> {
    let chat = authed(
        host,
        token,
        "POST",
        "/api/cloud/chats",
        Some(&json!({"title":"Sprint Review","project_id":pid})),
    )
    .await?;
    ensure!(
        chat.status == StatusCode::CREATED,
        "chat creation failed: {} {:?}",
        chat.status,
        chat.body
    );
    let chat = chat.body.context("missing chat record")?;
    let cid = chat["id"].as_str().context("missing chat id")?.to_owned();

    let switch = authed(
        host,
        token,
        "POST",
        &format!("/api/cloud/chats/{cid}/switch"),
        Some(&json!({"harness":"codex","model":"model-beta"})),
    )
    .await?;
    ensure!(
        switch.status == StatusCode::NOT_FOUND
            && switch.body == Some(Value::String("hosted runtime unavailable".into())),
        "unexpected switch response: {} {:?}",
        switch.status,
        switch.body
    );
    let rejected_events = authed(
        host,
        token,
        "GET",
        &format!("/api/cloud/chats/{cid}/events?after_seq=0"),
        None,
    )
    .await?;
    ensure!(
        rejected_events.status == StatusCode::OK && rejected_events.body == Some(json!([])),
        "unexpected chat events after rejected switch: {} {:?}",
        rejected_events.status,
        rejected_events.body
    );

    Ok(())
}
