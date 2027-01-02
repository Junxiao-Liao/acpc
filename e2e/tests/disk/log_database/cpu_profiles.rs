use super::*;
use acpc_e2e::host_client::launch_host_with_options;
use acpc_e2e::process::CliSession;

const LARGEST_STACKS: i64 = 1024 * 1024;

struct StoredProfile {
    duration_ms: i64,
    samples_per_second: i64,
    samples: i64,
    stacks: String,
}

async fn newest_profile(world: &AcpcWorld) -> anyhow::Result<StoredProfile> {
    let row = open_log(world)
        .await?
        .query(
            "SELECT duration_ms, samples_per_second, samples, stacks
            FROM cpu_profiles ORDER BY id DESC LIMIT 1",
            (),
        )
        .await?
        .next()
        .ok_or_else(|| anyhow::anyhow!("no CPU profile is stored"))?;
    Ok(StoredProfile {
        duration_ms: row.get(0)?,
        samples_per_second: row.get(1)?,
        samples: row.get(2)?,
        stacks: row.get(3)?,
    })
}

async fn host_with_profile(
    world: &AcpcWorld,
    seconds: &str,
) -> anyhow::Result<(CliSession, HostClient, PathBuf)> {
    let temporary = world.path("temporary");
    std::fs::create_dir_all(&temporary)?;
    let options = ["--shutdown-on-stdin-eof", "--cpu-profile", seconds];
    let environment = acpc_e2e::temporary_folder_variables(&temporary);
    let (host, client, _) = launch_host_with_options(world, &options, &environment).await?;
    Ok((host, client, temporary))
}

fn saved_line(world: &AcpcWorld) -> String {
    format!("CPU profile saved in {}", database(world).display())
}

#[tokio::test]
async fn a_host_stores_a_profile_with_the_names_of_its_functions() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (host, client, temporary) = host_with_profile(&world, "10").await?;
    while !host.stderr_so_far().contains("CPU profile") {
        fail_in_host(&client).await?;
    }
    host.wait_stderr(&saved_line(&world), 1, 10).await?;
    fail_in_host(&client).await?;

    let profile = newest_profile(&world).await?;
    assert!(profile.duration_ms >= 10_000, "{}", profile.duration_ms);
    assert_eq!(profile.samples_per_second, 99);
    assert!(profile.samples > 0, "no sample in {}", profile.duration_ms);
    let lines: Vec<(&str, i64)> = profile
        .stacks
        .lines()
        .map(|line| {
            let (stack, samples) = line
                .rsplit_once(' ')
                .ok_or_else(|| anyhow::anyhow!("no count in {line}"))?;
            Ok((stack, samples.parse()?))
        })
        .collect::<anyhow::Result<_>>()?;
    let counted: i64 = lines.iter().map(|(_, samples)| samples).sum();
    assert_eq!(counted, profile.samples, "{}", profile.stacks);
    assert!(
        lines.iter().any(|(stack, _)| stack.contains(";acpc")),
        "no function of acpc: {}",
        profile.stacks
    );
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    assert_eq!(
        std::fs::read_dir(&temporary)?.count(),
        0,
        "temporary files are left"
    );
    Ok(())
}

#[tokio::test]
async fn a_host_that_ends_early_stores_what_it_has() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (host, client, temporary) = host_with_profile(&world, "300").await?;
    wait_until("the files of the sampler", async || {
        std::fs::read_dir(&temporary)?
            .next()
            .ok_or_else(|| anyhow::anyhow!("no file yet"))??;
        Ok(())
    })
    .await?;
    fail_in_host(&client).await?;
    let ended = host.wait_exit(20).await?;
    assert!(ended.success(), "{}", ended.stderr);
    assert!(
        ended.stderr.contains(&saved_line(&world)),
        "{}",
        ended.stderr
    );
    let duration = newest_profile(&world).await?.duration_ms;
    assert!((0..300_000).contains(&duration), "{duration}");
    Ok(())
}

#[tokio::test]
async fn only_the_last_ten_profiles_are_kept() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    fail_once(&world).await;
    let log = open_log(&world).await?;
    log.execute_batch(
        "WITH RECURSIVE numbers (number) AS (
            SELECT 1 UNION ALL SELECT number + 1 FROM numbers WHERE number < 12
        ) INSERT INTO cpu_profiles (
            run_id, started_at_ms, duration_ms, samples_per_second, samples, stacks
        ) SELECT id, started_at_ms, 1, 99, number, 'main;old ' || number FROM program_runs, numbers",
    )
    .await?;
    let (host, _, _) = host_with_profile(&world, "300").await?;
    let ended = host.wait_exit(20).await?;
    assert!(ended.success(), "{}", ended.stderr);
    assert_eq!(number(&log, "SELECT COUNT(*) FROM cpu_profiles").await?, 10);
    let oldest = "SELECT MIN(samples) FROM cpu_profiles WHERE stacks LIKE 'main;old %'";
    assert_eq!(number(&log, oldest).await?, 4);
    let largest = number(&log, "SELECT MAX(LENGTH(stacks)) FROM cpu_profiles").await?;
    assert!(largest <= LARGEST_STACKS, "{largest}");
    Ok(())
}

#[tokio::test]
async fn a_profile_length_outside_the_limits_is_refused() -> anyhow::Result<()> {
    for seconds in ["0", "301", "long"] {
        let refused = acpc_e2e::acpc_world::run_capture(
            tokio::process::Command::new(acpc_e2e::resolve_acpc_host_bin())
                .args(["--workspace-root", ".", "--cpu-profile", seconds])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::piped())
                .stderr(std::process::Stdio::piped()),
            10,
        )
        .await;
        assert_eq!(refused.code, Some(2), "{seconds}: {refused:?}");
        assert!(refused.stderr.contains("--cpu-profile"), "{refused:?}");
    }
    Ok(())
}
