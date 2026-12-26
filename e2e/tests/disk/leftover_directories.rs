use tokio::time::Instant;

use super::support::*;

const PREFIXES: [&str; 2] = ["acpc-worker-bin-", "acpc-subagent-"];

struct TemporaryDirectories {
    root: PathBuf,
}

impl TemporaryDirectories {
    async fn seed(world: &AcpcWorld) -> anyhow::Result<Self> {
        let root = world.path("temporary");
        std::fs::create_dir(&root)?;
        let mut finished = tokio::process::Command::new(resolve_acpc_bin())
            .arg("--version")
            .stdout(std::process::Stdio::null())
            .spawn()?;
        let finished_pid = finished.id().expect("pid of the finished process");
        assert!(finished.wait().await?.success());
        for (suffix, pid) in [("crashed", finished_pid), ("running", std::process::id())] {
            for prefix in PREFIXES {
                let directory = root.join(format!("{prefix}{suffix}"));
                std::fs::create_dir(&directory)?;
                std::fs::write(directory.join("pid"), format!("{pid}\n"))?;
            }
        }
        Ok(Self { root })
    }

    fn exist(&self, suffix: &str) -> [bool; 2] {
        PREFIXES.map(|prefix| self.root.join(format!("{prefix}{suffix}")).exists())
    }

    async fn wait_until_swept(&self) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while self.exist("crashed").contains(&true) && Instant::now() < deadline {
            sleep(Duration::from_millis(20)).await;
        }
        assert_eq!(
            self.exist("crashed"),
            [false; 2],
            "directories of a crashed process were kept"
        );
        assert_eq!(
            self.exist("running"),
            [true; 2],
            "directories of a running process were removed"
        );
    }
}

#[tokio::test]
async fn a_session_without_workers_removes_directories_of_crashed_ones() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("solo", &simple_scenario("answer"));
    let directories = TemporaryDirectories::seed(&world).await?;
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .envs(acpc_e2e::temporary_folder_variables(&directories.root))
        .args(["--harness", "solo", "--prompt", "hello"]);
    let run = run_capture(&mut command, 15).await;
    assert!(run.success(), "{run:?}");
    directories.wait_until_swept().await;
    Ok(())
}

#[tokio::test]
async fn a_starting_host_removes_directories_of_crashed_sessions() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let directories = TemporaryDirectories::seed(&world).await?;
    let environment = acpc_e2e::temporary_folder_variables(&directories.root);
    let _host = launch_host_with_env(&world, false, &environment).await?;
    directories.wait_until_swept().await;
    Ok(())
}
