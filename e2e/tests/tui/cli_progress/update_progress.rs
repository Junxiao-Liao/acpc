use super::support::*;

fn copied_update_binary(world: &AcpcWorld, name: &str) -> anyhow::Result<std::path::PathBuf> {
    let install_dir = world.path(name);
    std::fs::create_dir_all(&install_dir)?;
    let copied = install_dir.join(format!("acpc{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &copied)?;
    Ok(copied)
}

fn update_env(server: &ChunkedHttpServer) -> Vec<(String, String)> {
    vec![
        (
            "ACPC_RELEASE_API_URL".into(),
            format!("{}/releases", server.url),
        ),
        (
            "ACPC_RELEASE_DOWNLOAD_URL".into(),
            format!("{}/download", server.url),
        ),
    ]
}

#[tokio::test]
async fn update_tty_renders_live_single_line_download_progress() -> anyhow::Result<()> {
    let Some(asset_name) = crate::onboarding::self_update::update_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let copied = copied_update_binary(&world, "tty-update-bin")?;
    let archive_bytes = noisy_update_archive(&world, asset_name, 512 * 1024)?;
    let second_half_gate = Arc::new(Notify::new());
    let server = ChunkedHttpServer::start(release_routes(
        asset_name,
        archive_bytes,
        16 * 1024,
        Some(Arc::clone(&second_half_gate)),
    ))
    .await?;
    let env = update_env(&server);
    let args = vec![
        "update".to_owned(),
        "--version".to_owned(),
        "9.9.9-test".to_owned(),
    ];
    let pty = PtySession::spawn_sized(
        copied.to_str().expect("UTF-8 binary"),
        &args,
        &env,
        &world.workspace,
        110,
        32,
    )?;
    let_the_download_end_once_it_shows_a_percentage(&pty, &second_half_gate).await?;
    let outcome = pty.wait_exit(20).await?;
    let raw = String::from_utf8_lossy(&outcome.output).into_owned();
    assert!(
        outcome.status.success(),
        "TTY update failed; output:\n{raw}"
    );
    for marker in ["[2/4]", "✓ Download acpc", "%", "█", "░"] {
        assert!(
            raw.contains(marker),
            "TTY update output missing {marker:?}:\n{raw}"
        );
    }
    assert!(
        raw.contains("KB/s") || raw.contains("MB/s"),
        "TTY update output missing throughput:\n{raw}"
    );
    assert!(
        redraws_one_status_line(&raw),
        "TTY update did not redraw and clear one status line:\n{raw}"
    );
    assert!(
        percent_below_100(&raw),
        "TTY update output had no intermediate percentage:\n{raw}"
    );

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
        "TTY-updated binary was not replaced: {} {}",
        verify.stdout,
        verify.stderr
    );
    Ok(())
}

#[tokio::test]
async fn update_tty_no_color_disables_redraws() -> anyhow::Result<()> {
    let Some(asset_name) = crate::onboarding::self_update::update_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let copied = copied_update_binary(&world, "no-color-update-bin")?;
    let archive_bytes = noisy_update_archive(&world, asset_name, 64 * 1024)?;
    let server =
        ChunkedHttpServer::start(release_routes(asset_name, archive_bytes, 16 * 1024, None))
            .await?;
    let mut env = update_env(&server);
    env.push(("NO_COLOR".into(), "1".into()));
    let args = vec![
        "update".to_owned(),
        "--version".to_owned(),
        "9.9.9-test".to_owned(),
    ];
    let pty = PtySession::spawn_sized(
        copied.to_str().expect("UTF-8 binary"),
        &args,
        &env,
        &world.workspace,
        110,
        32,
    )?;
    let outcome = pty.wait_exit(20).await?;
    let raw = String::from_utf8_lossy(&outcome.output).into_owned();
    assert!(
        outcome.status.success(),
        "NO_COLOR TTY update failed; output:\n{raw}"
    );
    for marker in ["[1/4]", "[2/4]", "[3/4]", "[4/4]"] {
        assert!(
            raw.contains(marker),
            "NO_COLOR TTY update missing stage {marker:?}:\n{raw}"
        );
    }
    assert!(
        !has_redraw_carriage_return(&raw) && (cfg!(windows) || !raw.contains("\x1b[")),
        "NO_COLOR TTY update emitted redraw or ANSI noise:\n{raw}"
    );
    Ok(())
}

#[tokio::test]
async fn update_piped_no_color_uses_clean_stage_lines() -> anyhow::Result<()> {
    let Some(asset_name) = crate::onboarding::self_update::update_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let copied = copied_update_binary(&world, "piped-update-bin")?;
    let archive_bytes = noisy_update_archive(&world, asset_name, 64 * 1024)?;
    let server =
        ChunkedHttpServer::start(release_routes(asset_name, archive_bytes, 16 * 1024, None))
            .await?;
    let mut command = tokio::process::Command::new(&copied);
    command
        .arg("update")
        .arg("--version")
        .arg("9.9.9-test")
        .env("ACPC_RELEASE_API_URL", format!("{}/releases", server.url))
        .env(
            "ACPC_RELEASE_DOWNLOAD_URL",
            format!("{}/download", server.url),
        )
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let updated = run_capture(&mut command, 20).await;
    assert!(
        updated.success(),
        "piped update failed: {}\nstdout: {}",
        updated.stderr,
        updated.stdout
    );
    for marker in ["[1/4]", "[2/4]", "[3/4]", "[4/4]"] {
        assert!(
            updated.stderr.contains(marker),
            "piped update missing stage {marker:?}; stderr:\n{}\nstdout:\n{}",
            updated.stderr,
            updated.stdout
        );
    }
    assert!(
        !has_redraw_carriage_return(&updated.stderr) && !updated.stderr.contains("\x1b["),
        "piped update emitted redraw or ANSI spam:\n{}",
        updated.stderr
    );
    assert!(
        !updated.stdout.contains("[2/4]") && !updated.stdout.contains('█'),
        "update progress leaked into stdout:\n{}",
        updated.stdout
    );
    Ok(())
}

#[tokio::test]
async fn update_refuses_an_archive_that_says_it_is_too_large() -> anyhow::Result<()> {
    let Some(asset_name) = crate::onboarding::self_update::update_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let copied = copied_update_binary(&world, "oversize-update-bin")?;
    let total = 1024 * 1024 * 1024 + 1;
    let server = ChunkedHttpServer::start(vec![ChunkedRoute {
        path: format!("/download/9.9.9-test/{asset_name}"),
        body: ChunkedBody::Zeros { len: total },
        chunk_size: 128 * 1024,
        second_half_gate: None,
        send_content_length: true,
    }])
    .await?;
    let mut command = tokio::process::Command::new(&copied);
    command
        .arg("update")
        .arg("--version")
        .arg("9.9.9-test")
        .env("ACPC_RELEASE_API_URL", format!("{}/releases", server.url))
        .env(
            "ACPC_RELEASE_DOWNLOAD_URL",
            format!("{}/download", server.url),
        )
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let updated = run_capture(&mut command, 20).await;
    assert!(
        !updated.success(),
        "oversized archive unexpectedly updated successfully:\n{}\n{}",
        updated.stdout,
        updated.stderr
    );
    assert!(
        updated.stderr.contains("the download is too large"),
        "oversized archive error missing size-limit detail:\n{}",
        updated.stderr
    );
    let written = server.written_bytes_once_a_body_ended().await?;
    assert!(
        written < total,
        "client consumed the whole oversized archive before failing: {written} bytes written"
    );
    Ok(())
}
