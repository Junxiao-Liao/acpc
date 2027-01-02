use super::support::*;

fn shell_asset_name() -> Option<&'static str> {
    crate::onboarding::self_update::update_asset_name()
}

fn shell_install_env(
    server: &ChunkedHttpServer,
    install_dir: &Path,
    home: &Path,
) -> Vec<(String, String)> {
    vec![
        ("HOME".into(), home.display().to_string()),
        (
            "ACPC_RELEASE_API_URL".into(),
            format!("{}/releases", server.url),
        ),
        (
            "ACPC_RELEASE_DOWNLOAD_URL".into(),
            format!("{}/download", server.url),
        ),
        ("ACPC_INSTALL_DIR".into(), install_dir.display().to_string()),
    ]
}

fn shell_install_args(script: &Path, extra: &[&str]) -> Vec<String> {
    let mut args = vec![
        script.display().to_string(),
        "--version".into(),
        "9.9.9-test".into(),
    ];
    args.extend(extra.iter().map(|arg| (*arg).to_owned()));
    args
}

#[tokio::test]
async fn install_sh_tty_shows_live_download_progress() -> anyhow::Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Ok(());
    }
    let Some(asset_name) = shell_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let archive_bytes = noisy_update_archive(&world, asset_name, 384 * 1024)?;
    let second_half_gate = Arc::new(Notify::new());
    let server = ChunkedHttpServer::start(release_routes(
        asset_name,
        archive_bytes,
        8 * 1024,
        Some(Arc::clone(&second_half_gate)),
    ))
    .await?;
    let install_dir = world.path("install-sh-tty-bin");
    let home = world.path("install-sh-tty-home");
    std::fs::create_dir_all(&home)?;
    let script = install_script_path("install.sh");
    let args = shell_install_args(&script, &["--no-modify-path"]);
    let mut env = shell_install_env(&server, &install_dir, &home);
    env.push(("ACPC_NON_INTERACTIVE".into(), "0".into()));
    let pty = PtySession::spawn_sized("sh", &args, &env, &world.workspace, 110, 32)?;
    let_the_download_end_once_it_shows_a_percentage(&pty, &second_half_gate).await?;
    let outcome = pty.wait_exit(30).await?;
    let raw = String::from_utf8_lossy(&outcome.output).into_owned();
    assert!(
        outcome.status.success(),
        "interactive install.sh failed; output:\n{raw}"
    );
    for marker in ["[1/4]", "[2/4]", "[3/4]", "[4/4]", "%"] {
        assert!(
            raw.contains(marker),
            "interactive install.sh output missing {marker:?}:\n{raw}"
        );
    }
    assert!(
        has_redraw_carriage_return(&raw),
        "interactive install.sh did not redraw download progress:\n{raw}"
    );
    assert!(
        percent_below_100(&raw),
        "interactive install.sh output had no intermediate percentage:\n{raw}"
    );
    assert!(
        install_dir.join("acpc").exists(),
        "interactive install.sh did not install the binary"
    );
    Ok(())
}

#[tokio::test]
async fn install_sh_noninteractive_stays_clean_and_silent() -> anyhow::Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Ok(());
    }
    let Some(asset_name) = shell_asset_name() else {
        return Ok(());
    };
    let world = AcpcWorld::new();
    let archive_bytes = noisy_update_archive(&world, asset_name, 32 * 1024)?;
    let server =
        ChunkedHttpServer::start(release_routes(asset_name, archive_bytes, 16 * 1024, None))
            .await?;
    let install_dir = world.path("install-sh-piped-bin");
    let home = world.path("install-sh-piped-home");
    std::fs::create_dir_all(&home)?;
    let script = install_script_path("install.sh");
    let args = shell_install_args(&script, &["--yes"]);
    let mut command = tokio::process::Command::new("sh");
    command
        .args(&args)
        .envs(shell_install_env(&server, &install_dir, &home))
        .env("ACPC_NON_INTERACTIVE", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let installed = run_capture(&mut command, 30).await;
    assert!(
        installed.success(),
        "non-interactive install.sh failed: {}\nstdout: {}",
        installed.stderr,
        installed.stdout
    );
    let combined = format!("{}{}", installed.stdout, installed.stderr);
    for marker in ["[1/4]", "[2/4]", "[3/4]", "[4/4]"] {
        assert!(
            combined.contains(marker),
            "non-interactive install.sh missing stage {marker:?}:\n{combined}"
        );
    }
    assert!(
        !has_redraw_carriage_return(&combined)
            && !combined.contains("\x1b[")
            && !combined.contains('%'),
        "non-interactive install.sh emitted progress noise:\n{combined}"
    );
    let binary = install_dir.join("acpc");
    assert!(binary.exists(), "non-interactive install.sh missing binary");
    let mut version = tokio::process::Command::new(&binary);
    version
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let version = run_capture(&mut version, 10).await;
    assert!(
        version.success() && version.stdout.contains("acpc 9.9.9-test"),
        "installed shell binary did not run: {} {}",
        version.stdout,
        version.stderr
    );
    Ok(())
}

fn powershell_install_args(script: &Path, install_dir: &Path, noninteractive: bool) -> Vec<String> {
    let mut args = vec![
        "-NoProfile".into(),
        "-ExecutionPolicy".into(),
        "Bypass".into(),
        "-File".into(),
        script.display().to_string(),
        "-Version".into(),
        "9.9.9-test".into(),
        "-InstallDir".into(),
        install_dir.display().to_string(),
        "-NoModifyPath".into(),
    ];
    if noninteractive {
        args.push("-NonInteractive".into());
    }
    args
}

fn powershell_install_env(server: &ChunkedHttpServer) -> Vec<(String, String)> {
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
async fn install_ps1_tty_shows_live_download_progress() -> anyhow::Result<()> {
    if !cfg!(target_os = "windows") {
        return Ok(());
    }
    let world = AcpcWorld::new();
    let asset = "acpc-x86_64-pc-windows-msvc.zip";
    let archive_bytes = noisy_update_archive(&world, asset, 512 * 1024)?;
    let second_half_gate = Arc::new(Notify::new());
    let server = ChunkedHttpServer::start(release_routes(
        asset,
        archive_bytes,
        8 * 1024,
        Some(Arc::clone(&second_half_gate)),
    ))
    .await?;
    let install_dir = world.path("install-ps1-tty-bin");
    let script = install_script_path("install.ps1");
    let args = powershell_install_args(&script, &install_dir, false);
    let mut env = powershell_install_env(&server);
    env.push(("ACPC_NON_INTERACTIVE".into(), "0".into()));
    let pty = PtySession::spawn_sized("powershell", &args, &env, &world.workspace, 110, 32)?;
    let_the_download_end_once_it_shows_a_percentage(&pty, &second_half_gate).await?;
    let outcome = pty.wait_exit(40).await?;
    let raw = String::from_utf8_lossy(&outcome.output).into_owned();
    assert!(
        outcome.status.success(),
        "interactive install.ps1 failed; output:\n{raw}"
    );
    for marker in ["[1/4]", "[2/4]", "[3/4]", "[4/4]", "%"] {
        assert!(
            raw.contains(marker),
            "interactive install.ps1 output missing {marker:?}:\n{raw}"
        );
    }
    assert!(
        has_redraw_carriage_return(&raw),
        "interactive install.ps1 did not redraw download progress:\n{raw}"
    );
    assert!(
        percent_below_100(&raw),
        "interactive install.ps1 output had no intermediate percentage:\n{raw}"
    );
    assert!(
        install_dir.join("acpc.exe").exists(),
        "interactive install.ps1 did not install the binary"
    );
    Ok(())
}

#[tokio::test]
async fn install_ps1_noninteractive_uses_clean_stage_lines() -> anyhow::Result<()> {
    if !cfg!(target_os = "windows") {
        return Ok(());
    }
    let world = AcpcWorld::new();
    let asset = "acpc-x86_64-pc-windows-msvc.zip";
    let archive_bytes = noisy_update_archive(&world, asset, 512 * 1024)?;
    let server =
        ChunkedHttpServer::start(release_routes(asset, archive_bytes, 16 * 1024, None)).await?;
    let install_dir = world.path("install-ps1-piped-bin");
    let script = install_script_path("install.ps1");
    let args = powershell_install_args(&script, &install_dir, true);
    let mut command = tokio::process::Command::new("powershell");
    command
        .args(&args)
        .envs(powershell_install_env(&server))
        .env("ACPC_NON_INTERACTIVE", "1")
        .env_remove("PSModulePath")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let installed = run_capture(&mut command, 40).await;
    assert!(
        installed.success(),
        "non-interactive install.ps1 failed: {}\nstdout: {}",
        installed.stderr,
        installed.stdout
    );
    let combined = format!("{}{}", installed.stdout, installed.stderr);
    for marker in ["[1/4]", "[2/4]", "[3/4]", "[4/4]"] {
        assert!(
            combined.contains(marker),
            "non-interactive install.ps1 missing stage {marker:?}:\n{combined}"
        );
    }
    assert!(
        !has_redraw_carriage_return(&combined)
            && !combined.contains("\x1b[")
            && !combined.contains('%'),
        "non-interactive install.ps1 emitted progress noise:\n{combined}"
    );
    let binary = install_dir.join("acpc.exe");
    assert!(
        binary.exists(),
        "non-interactive install.ps1 missing binary"
    );
    let mut version = tokio::process::Command::new(&binary);
    version
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let version = run_capture(&mut version, 10).await;
    assert!(
        version.success() && version.stdout.contains("acpc 9.9.9-test"),
        "installed PowerShell binary did not run: {} {}",
        version.stdout,
        version.stderr
    );
    Ok(())
}
