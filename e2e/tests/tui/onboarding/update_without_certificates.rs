use super::support::*;

#[tokio::test]
async fn checks_for_updates_on_a_system_without_root_certificates() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let latest = serde_json::to_vec(&json!({"tag_name": "9.9.9-test"}))?;
    let server = StaticHttpServer::start(vec![("/releases/latest".into(), latest)]).await?;

    let mut command = tokio::process::Command::new(acpc_e2e::resolve_acpc_bin());
    command
        .args(["update", "--check"])
        .env("ACPC_RELEASE_API_URL", format!("{}/releases", server.url))
        .env("SSL_CERT_FILE", world.path("no-certificates.pem"))
        .env("SSL_CERT_DIR", world.path("no-certificates"))
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let checked = run_capture(&mut command, 15).await;
    assert!(
        checked.success() && checked.stdout.contains("9.9.9-test"),
        "{}\n{}",
        checked.stdout,
        checked.stderr
    );
    Ok(())
}
