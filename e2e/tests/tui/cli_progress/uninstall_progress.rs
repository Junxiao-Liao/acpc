use super::support::*;

fn copied_uninstall_binary(install_dir: &Path) -> anyhow::Result<std::path::PathBuf> {
    std::fs::create_dir_all(install_dir)?;
    let copied = install_dir.join(format!("acpc{}", std::env::consts::EXE_SUFFIX));
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &copied)?;
    Ok(copied)
}

#[tokio::test]
async fn uninstall_tty_purge_renders_live_item_progress() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let install_dir = world.path("tty-uninstall-bin");
    let copied = copied_uninstall_binary(&install_dir)?;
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
    for marker in ["█", "░", "items", "Deleted "] {
        assert!(
            raw.contains(marker),
            "TTY uninstall output missing {marker:?}:\n{raw}"
        );
    }
    assert!(
        redraws_one_status_line(&raw),
        "TTY uninstall did not redraw and clear one status line:\n{raw}"
    );
    assert!(
        regex::Regex::new(r"\[[0-9]+/[0-9]+\]")
            .expect("regex")
            .is_match(&raw),
        "TTY uninstall output missing step progress:\n{raw}"
    );
    let item_progress =
        regex::Regex::new(r"\((?P<done>[0-9]+) / (?P<total>[0-9]+) items, ").expect("regex");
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
        "TTY uninstall output had no intermediate item progress:\n{raw}"
    );
    assert!(!copied.exists(), "TTY uninstall left the binary behind");
    assert!(!data_dir.exists(), "TTY purge uninstall left data behind");
    Ok(())
}

async fn uninstall_in_a_pipe(
    binary: &Path,
    data_dir: &Path,
    home: &Path,
    flags: &[&str],
) -> anyhow::Result<acpc_e2e::acpc_world::Completed> {
    std::fs::create_dir_all(data_dir)?;
    std::fs::write(data_dir.join("acpc.db"), "sessions")?;
    let mut command = tokio::process::Command::new(binary);
    command
        .arg("--data-dir")
        .arg(data_dir)
        .arg("uninstall")
        .args(flags)
        .env("NO_COLOR", "1")
        .env("HOME", home)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .kill_on_drop(true);
    let removed = run_capture(&mut command, 15).await;
    assert!(removed.success(), "piped uninstall failed: {removed:?}");
    assert!(!binary.exists(), "piped uninstall left the binary behind");
    Ok(removed)
}

#[tokio::test]
async fn uninstall_in_a_pipe_names_each_step_and_each_result_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let install_dir = world.path("piped-uninstall-bin");
    let data_dir = world.path("piped-uninstall-data");
    let home = world.path("piped-uninstall-home");
    std::fs::create_dir_all(&home)?;

    let copied = copied_uninstall_binary(&install_dir)?;
    let program = dunce::canonicalize(&copied)?;
    let removed = uninstall_in_a_pipe(&copied, &data_dir, &home, &["--yes"]).await?;
    assert_eq!(removed.stderr, "[1/1] Delete the program\n");
    assert_eq!(
        removed.stdout,
        format!(
            "Deleted {}\nKept {} (sessions and settings)\n",
            program.display(),
            data_dir.display()
        )
    );
    assert!(
        data_dir.join("acpc.db").exists(),
        "non-purge uninstall removed retained data"
    );

    let copied = copied_uninstall_binary(&install_dir)?;
    let removed = uninstall_in_a_pipe(&copied, &data_dir, &home, &["--yes", "--purge"]).await?;
    assert_eq!(
        removed.stderr,
        "[1/3] Delete the program\n[2/3] Delete the data\n[3/3] Clean up PATH\n"
    );
    assert_eq!(
        removed.stdout,
        format!(
            "Deleted {}\nDeleted {}\n",
            program.display(),
            data_dir.display()
        )
    );
    assert!(!data_dir.exists(), "purge left the data behind");
    Ok(())
}
