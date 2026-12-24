use super::support::*;

#[tokio::test]
async fn uninstall() -> anyhow::Result<()> {
    if !cfg!(any(target_os = "linux", target_os = "macos")) {
        return Ok(());
    }
    let world = AcpcWorld::new();
    let install_dir = world.path("uninstall-bin");
    std::fs::create_dir_all(&install_dir)?;
    let data_keep = world.path("uninstall-data-keep");
    std::fs::create_dir_all(&data_keep)?;
    std::fs::write(data_keep.join("acpc.db"), "dummy")?;

    let bin_keep = install_dir.join("acpc-keep");
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &bin_keep)?;

    let uninstall_command = |binary: &Path, data_dir: &Path, extra: &[&str]| {
        let mut command = tokio::process::Command::new(binary);
        command
            .arg("--data-dir")
            .arg(data_dir)
            .arg("uninstall")
            .args(extra)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        command
    };

    let denied = run_capture(&mut uninstall_command(&bin_keep, &data_keep, &[]), 10).await;
    assert!(
        !denied.success() && denied.stderr.contains("--yes"),
        "non-interactive uninstall without --yes should fail: {}",
        denied.stderr
    );
    assert!(
        bin_keep.exists(),
        "binary should remain when uninstall is refused"
    );

    let removed = run_capture(
        &mut uninstall_command(&bin_keep, &data_keep, &["--yes"]),
        10,
    )
    .await;
    assert!(
        removed.success(),
        "uninstall --yes failed: {}",
        removed.stderr
    );
    assert!(!bin_keep.exists(), "binary should be deleted");
    assert!(
        data_keep.join("acpc.db").exists(),
        "local data should be kept without --purge"
    );

    let fake_home = world.path("fake-home");
    std::fs::create_dir_all(&fake_home)?;
    let bashrc = fake_home.join(".bashrc");
    std::fs::write(
        &bashrc,
        format!(
            "export FOO=1\nexport PATH=\"{}:$PATH\"\n",
            install_dir.display()
        ),
    )?;
    let data_purge = world.path("uninstall-data-purge");
    std::fs::create_dir_all(&data_purge)?;
    std::fs::write(data_purge.join("acpc.db"), "dummy")?;
    let bin_purge = install_dir.join("acpc-purge");
    std::fs::copy(acpc_e2e::resolve_acpc_bin(), &bin_purge)?;

    let mut purge_command = uninstall_command(&bin_purge, &data_purge, &["--purge", "-y"]);
    purge_command.env("HOME", &fake_home);
    let purged = run_capture(&mut purge_command, 10).await;
    assert!(
        purged.success(),
        "uninstall --purge -y failed: {}",
        purged.stderr
    );
    assert!(!bin_purge.exists(), "binary should be deleted on purge");
    assert!(!data_purge.exists(), "data dir should be deleted on purge");
    let bashrc_after = std::fs::read_to_string(&bashrc)?;
    assert_eq!(
        bashrc_after, "export FOO=1\n",
        "PATH line should be stripped from .bashrc: {bashrc_after:?}"
    );
    Ok(())
}
