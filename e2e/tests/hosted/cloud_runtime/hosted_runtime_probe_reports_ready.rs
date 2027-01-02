use super::support::*;
use acpc_e2e::failure_details::ShownAsyncCommand;
use acpc_e2e::waiting::LONGEST_WAIT;

#[tokio::test]
async fn hosted_runtime_probe_reports_ready() -> anyhow::Result<()> {
    let root = acpc_e2e::temporary_folder()?;
    let runtime = write_runtime_fixture(&root.path().join("runtime"), true, false)?;
    let output = timeout(
        LONGEST_WAIT,
        tokio::process::Command::new(resolve_acpc_host_bin())
            .arg("--check-agents-config")
            .arg(&runtime)
            .shown_output(),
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
