use super::support::*;

pub fn artifact_entries(tmp_dir: &Path, prefix: &str) -> Vec<String> {
    let mut matching: Vec<String> = tmp_leftovers(tmp_dir)
        .into_iter()
        .filter(|name| name.starts_with(prefix))
        .collect();
    matching.sort();
    matching
}

pub fn pid_tag(tmp_dir: &Path, name: &str) -> Option<u32> {
    let contents = std::fs::read_to_string(tmp_dir.join(name).join("pid")).ok()?;
    contents.strip_suffix('\n')?.parse::<u32>().ok()
}

pub async fn wait_for_artifacts(tmp_dir: &Path) -> anyhow::Result<(Vec<String>, Vec<String>)> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(15);
    loop {
        let shims = artifact_entries(tmp_dir, "acpc-worker-bin-");
        let sockets = artifact_entries(tmp_dir, "acpc-subagent-");
        let tagged = shims
            .iter()
            .chain(sockets.iter())
            .all(|name| pid_tag(tmp_dir, name).is_some());
        if !shims.is_empty() && !sockets.is_empty() && tagged {
            return Ok((shims, sockets));
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!(
                "timed out waiting for ipc temp artifacts: {:?}",
                tmp_leftovers(tmp_dir)
            );
        }
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    }
}

pub async fn run_scavenger(world: &AcpcWorld, tmp_dir: &Path) -> acpc_e2e::acpc_world::Completed {
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .env("TMPDIR", tmp_dir)
        .env("ACPC_SCAVENGE_GRACE_MS", "0")
        .args([
            "--harness",
            "lead",
            "--cwd",
            &workspace,
            "--prompt",
            "ping",
            "--worker",
            "worker",
            "--allow-automated-workers",
        ]);
    run_capture(&mut command, 15).await
}

pub fn scavenger_world() -> AcpcWorld {
    let world = AcpcWorld::new();
    let (mut lead, _, _) = orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![script(Some("ping"), vec![text("pong\n"), finish()])];
    let (worker, _, _) = orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    world
}

#[tokio::test]
async fn sigkill_orphans_scavenged_while_live_artifacts_survive() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    lead.prompts = vec![script(
        Some(SCAVENGE_ROOT),
        vec![
            Step::WaitFile {
                path: wp(&world, "never-written-scavenge-gate"),
                timeout_ms: Some(120_000),
            },
            finish(),
        ],
    )];
    let (worker, worker_log, _) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let (_, _, lead_pid) = role_paths(&world, "lead");
    let tmp_dir = world.path("tmpartifacts");
    std::fs::create_dir(&tmp_dir)?;
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .env("TMPDIR", &tmp_dir)
        .args([
            "--harness",
            "lead",
            "--cwd",
            &workspace,
            "--prompt",
            SCAVENGE_ROOT,
            "--worker",
            "worker",
            "--allow-automated-workers",
        ]);
    let session = CliSession::spawn_command(command)?;
    let cli_pid = session.pid();
    let (shims, sockets) = wait_for_artifacts(&tmp_dir).await?;
    for name in shims.iter().chain(sockets.iter()) {
        assert_eq!(
            pid_tag(&tmp_dir, name),
            Some(cli_pid),
            "artifact {name} is not tagged with the owning process id"
        );
    }
    let scavenger = scavenger_world();
    let first = run_scavenger(&scavenger, &tmp_dir).await;
    assert!(
        first.success(),
        "first scavenging invocation failed: {}",
        first.stderr
    );
    for name in shims.iter().chain(sockets.iter()) {
        assert!(
            tmp_dir.join(name).is_dir(),
            "live artifact {name} was scavenged while its owner process is alive"
        );
    }
    nix::sys::signal::kill(
        nix::unistd::Pid::from_raw(cli_pid as i32),
        nix::sys::signal::Signal::SIGKILL,
    )
    .expect("sigkill cli");
    let completed = session.wait_exit(10).await?;
    assert!(
        !completed.success(),
        "sigkilled cli unexpectedly reported success"
    );
    assert!(
        wait_for_pid_exit(cli_pid, 5).await,
        "sigkilled cli process is still alive"
    );
    let harness_pid = read_pid(&lead_pid).expect("lead pid file");
    assert!(
        wait_for_pid_exit(harness_pid, 5).await,
        "lead harness process {harness_pid} survived the cli sigkill"
    );
    let second = run_scavenger(&scavenger, &tmp_dir).await;
    assert!(
        second.success(),
        "second scavenging invocation failed: {}",
        second.stderr
    );
    let leftover_shims = artifact_entries(&tmp_dir, "acpc-worker-bin-");
    let leftover_sockets = artifact_entries(&tmp_dir, "acpc-subagent-");
    assert!(
        leftover_shims.is_empty() && leftover_sockets.is_empty(),
        "orphaned temp artifacts were not scavenged: shims={leftover_shims:?} sockets={leftover_sockets:?} all={:?}",
        tmp_leftovers(&tmp_dir)
    );
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}
