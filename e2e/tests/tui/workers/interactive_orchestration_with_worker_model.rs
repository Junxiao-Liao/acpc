use super::support::*;
use acpc_e2e::failure_details::ShownCommand;

pub fn run_plain(
    world: &AcpcWorld,
    extra_args: &[&str],
    input: &str,
) -> anyhow::Result<(i32, String, String)> {
    let mut command = std::process::Command::new(resolve_acpc_bin());
    command
        .arg("--cwd")
        .arg(&world.workspace)
        .arg("--data-dir")
        .arg(&world.data_dir);
    let output = command.args(extra_args).shown_output_with_input(input)?;
    Ok((
        output.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    ))
}

#[tokio::test]
async fn interactive_orchestration_with_worker_model() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lead = lead_scenario(
        &world,
        lead_scripts_single("check pty", "lead-final: results synthesis"),
    );
    let worker = worker_scenario(&world, worker_success_steps());
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let (code, stdout, stderr) = run_plain(
        &world,
        &[
            "--plain",
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        "first orchestrated turn\n",
    )?;
    ensure!(code == 0, "interactive orchestration failed: {stderr}");
    ensure!(
        stderr.contains("automated use of a consumer subscription (worker)"),
        "missing consumer ToS warning: {stderr}"
    );
    ensure!(
        stderr.contains("worker-done(model-beta)"),
        "missing per-tier model worker output on stderr: {stderr}"
    );
    ensure!(
        !stdout.contains("worker-done(model-beta)"),
        "worker scoped activity polluted the answer stream: {stdout}"
    );
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
