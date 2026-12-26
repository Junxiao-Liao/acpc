use super::support::*;

#[tokio::test]
async fn hosted_runtime_probe_reports_ready() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let root = acpc_e2e::temporary_folder()?;
    let runtime = write_runtime_fixture(&root.path().join("runtime"), true, false)?;
    let output = timeout(
        Duration::from_secs(15),
        tokio::process::Command::new(resolve_acpc_host_bin())
            .arg("--check-hosted-runtime")
            .arg(&runtime)
            .output(),
    )
    .await??;
    ensure!(
        output.status.success(),
        "hosted runtime probe failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    ensure!(
        output.stdout == b"Hosted runtime ready\n",
        "unexpected probe stdout {:?}",
        String::from_utf8_lossy(&output.stdout)
    );
    Ok(())
}
