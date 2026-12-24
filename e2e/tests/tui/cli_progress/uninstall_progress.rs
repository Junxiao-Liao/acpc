use super::support::*;

fn copied_uninstall_binary(
    world: &AcpcWorld,
    install_dir: &Path,
) -> anyhow::Result<std::path::PathBuf> {
    std::fs::create_dir_all(install_dir)?;
    let copied = install_dir.join("acpc");
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &copied)?;
    Ok(copied)
}

#[tokio::test]
async fn uninstall_tty_purge_renders_live_item_progress() -> anyhow::Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Ok(());
    }
    let world = AcpcWorld::new();
    let install_dir = world.path("tty-uninstall-bin");
    let copied = copied_uninstall_binary(&world, &install_dir)?;
    let data_dir = world.path("tty-uninstall-data");
    std::fs::create_dir_all(&data_dir)?;
    for index in 0..2_400 {
        std::fs::write(
            data_dir.join(format!("purge-{index:04}.dat")),
            format!("payload-{index:04}\n"),
        )?;
    }
    let fake_home = world.path("tty-uninstall-home");
    std::fs::create_dir_all(&fake_home)?;
    let data_arg = data_dir.display().to_string();
    let args = vec![
        "--data-dir".to_owned(),
        data_arg,
        "uninstall".to_owned(),
        "--purge".to_owned(),
        "--yes".to_owned(),
    ];
    let env = vec![("HOME".into(), fake_home.display().to_string())];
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
        "TTY purge uninstall failed; output:\n{raw}"
    );
    for marker in ["█", "░", "files", "acpc has been uninstalled"] {
        assert!(
            raw.contains(marker),
            "TTY uninstall output missing {marker:?}:\n{raw}"
        );
    }
    assert!(
        raw.contains('\r') && raw.contains("\x1b[K"),
        "TTY uninstall did not redraw and clear one status line:\n{raw}"
    );
    assert!(
        regex::Regex::new(r"\[[0-9]+/[0-9]+\]")
            .expect("regex")
            .is_match(&raw),
        "TTY uninstall output missing step progress:\n{raw}"
    );
    let item_progress = regex::Regex::new(r"\((?P<done>[0-9]+) / (?P<total>[0-9]+) files\)")
        .expect("regex");
    let intermediate = item_progress.captures_iter(&raw).any(|capture| {
        let done = capture
            .name("done")
            .and_then(|value| value.as_str().parse::<usize>().ok())
            .unwrap_or(0);
        let total = capture
            .name("total")
            .and_then(|value| value.as_str().parse::<usize>().ok())
            .unwrap_or(0);
        done < total
    });
    assert!(
        intermediate,
        "TTY uninstall output had no intermediate file progress:\n{raw}"
    );
    assert!(!copied.exists(), "TTY uninstall left the binary behind");
    assert!(!data_dir.exists(), "TTY purge uninstall left data behind");
    Ok(())
}

#[tokio::test]
async fn uninstall_piped_no_color_uses_plain_step_lines() -> anyhow::Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Ok(());
    }
    let world = AcpcWorld::new();
    let install_dir = world.path("piped-uninstall-bin");
    let copied = copied_uninstall_binary(&world, &install_dir)?;
    let data_dir = world.path("piped-uninstall-data");
    std::fs::create_dir_all(&data_dir)?;
    std::fs::write(data_dir.join("acpc.db"), "retained")?;
    let mut command = tokio::process::Command::new(&copied);
    command
        .arg("--data-dir")
        .arg(&data_dir)
        .arg("uninstall")
        .arg("--yes")
        .env("NO_COLOR", "1")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let removed = run_capture(&mut command, 15).await;
    assert!(
        removed.success(),
        "piped uninstall failed: {}\nstdout: {}",
        removed.stderr,
        removed.stdout
    );
    let steps = regex::Regex::new(r"(?m)^\[[0-9]+/[0-9]+\]")
        .expect("regex")
        .find_iter(&removed.stderr)
        .map(|found| found.as_str().to_owned())
        .collect::<std::collections::BTreeSet<_>>();
    assert!(
        steps.len() >= 2,
        "piped uninstall did not emit multiple plain step lines; stderr:\n{}\nstdout:\n{}",
        removed.stderr,
        removed.stdout
    );
    assert!(
        !removed.stderr.contains('\r') && !removed.stderr.contains("\x1b["),
        "piped uninstall emitted redraw or ANSI spam:\n{}",
        removed.stderr
    );
    assert!(
        !removed.stdout.contains('█') && !removed.stdout.contains('░'),
        "uninstall progress leaked into stdout:\n{}",
        removed.stdout
    );
    assert!(!copied.exists(), "piped uninstall left the binary behind");
    assert!(
        data_dir.join("acpc.db").exists(),
        "non-purge uninstall removed retained data"
    );
    Ok(())
}
