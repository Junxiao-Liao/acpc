use super::support::*;

pub fn update_asset_name() -> Option<&'static str> {
    if cfg!(all(target_os = "linux", target_arch = "x86_64")) {
        Some("acpc-x86_64-unknown-linux-gnu.tar.gz")
    } else if cfg!(all(target_os = "linux", target_arch = "aarch64")) {
        Some("acpc-aarch64-unknown-linux-gnu.tar.gz")
    } else if cfg!(all(target_os = "macos", target_arch = "aarch64")) {
        Some("acpc-aarch64-apple-darwin.tar.gz")
    } else if cfg!(all(target_os = "windows", target_arch = "x86_64")) {
        Some("acpc-x86_64-pc-windows-msvc.zip")
    } else {
        None
    }
}

#[tokio::test]
async fn self_update() -> anyhow::Result<()> {
    let Some(asset_name) = update_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let install_dir = world.path("self-update-bin");
    std::fs::create_dir_all(&install_dir)?;
    let copied = install_dir.join(format!("acpc{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &copied)?;

    let archive_bytes = noisy_update_archive(&world, asset_name, 64 * 1024)?;
    let digest = sha256_hex(&archive_bytes);
    let sums = format!("{digest}  {asset_name}\n").into_bytes();
    let meta = serde_json::to_vec(&json!({"tag_name": "9.9.9-test"}))?;

    let server = StaticHttpServer::start(vec![
        ("/releases/latest".into(), meta),
        (format!("/download/9.9.9-test/{asset_name}"), archive_bytes),
        ("/download/9.9.9-test/SHA256SUMS.txt".into(), sums),
    ])
    .await?;

    let release_api = format!("{}/releases", server.url);
    let release_download = format!("{}/download", server.url);

    let mut check_command = tokio::process::Command::new(&copied);
    check_command
        .arg("update")
        .arg("--check")
        .env("ACPC_RELEASE_API_URL", &release_api)
        .env("ACPC_RELEASE_DOWNLOAD_URL", &release_download)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let checked = run_capture(&mut check_command, 15).await;
    assert!(
        checked.success(),
        "update --check failed: {}",
        checked.stderr
    );
    assert!(
        checked.stdout.contains("9.9.9-test"),
        "unexpected check output: {}",
        checked.stdout
    );

    let mut update_command = tokio::process::Command::new(&copied);
    update_command
        .arg("update")
        .env("ACPC_RELEASE_API_URL", &release_api)
        .env("ACPC_RELEASE_DOWNLOAD_URL", &release_download)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let updated = run_capture(&mut update_command, 15).await;
    assert!(updated.success(), "update failed: {}", updated.stderr);
    assert!(
        updated.stdout.contains("9.9.9-test"),
        "unexpected update output: {}",
        updated.stdout
    );
    drop(server);

    let mut verify_command = tokio::process::Command::new(&copied);
    verify_command
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let verify = run_capture(&mut verify_command, 10).await;
    assert!(
        verify.success() && verify.stdout.contains("acpc 9.9.9-test"),
        "binary was not replaced: {} {}",
        verify.stdout,
        verify.stderr
    );
    Ok(())
}
