use super::support::*;
use acpc_e2e::process_control::kill_process;

const DATABASE_FILES: [&str; 3] = ["acpc.db", "acpc.db-wal", "acpc.db-shm"];
const PIECES: usize = 180;

struct KilledApp {
    world: AcpcWorld,
    files: Vec<(PathBuf, Vec<u8>)>,
}

impl KilledApp {
    async fn while_answering() -> anyhow::Result<Self> {
        let world = AcpcWorld::new();
        let release = world.path("never-released").display().to_string();
        let mut scenario = Scenario::v1();
        scenario.prompts = vec![PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::Chunks {
                    pieces: (0..PIECES).map(|index| format!("[part {index}]")).collect(),
                    message_id: None,
                },
                Step::WaitFile {
                    path: release,
                    timeout_ms: Some(60_000),
                },
            ],
        }];
        world.seed_fake_harness("killed", &scenario);
        let mut command = world.command();
        command
            .current_dir(&world.workspace)
            .args(["--harness", "killed", "--prompt", "hello"]);
        let app = CliSession::spawn_command(command)?;
        app.wait_stdout(&format!("[part {}]", PIECES - 1), 1, 20)
            .await?;
        wait_until_pieces_are_stored(&world).await?;
        assert!(kill_process(app.pid()), "failed to kill acpc");
        app.wait_exit(10).await?;
        let files = DATABASE_FILES
            .iter()
            .map(|name| world.data_dir.join(name))
            .filter(|path| path.exists())
            .map(|path| std::fs::read(&path).map(|bytes| (path, bytes)))
            .collect::<std::io::Result<Vec<_>>>()?;
        Ok(Self { world, files })
    }

    fn restore(&self) -> anyhow::Result<()> {
        for (path, bytes) in &self.files {
            std::fs::write(path, bytes)?;
        }
        Ok(())
    }

    fn wal(&self) -> PathBuf {
        self.world.data_dir.join("acpc.db-wal")
    }

    async fn assert_usable(&self, damage: &str) -> anyhow::Result<()> {
        let starts = futures_util::future::join_all(
            (0..4).map(|_| self.world.run(&["harness", "list"], 30)),
        )
        .await;
        for start in starts {
            assert!(start.success(), "{damage}: {}", start.stderr);
            assert!(start.stdout.contains("killed"), "{damage}: {start:?}");
        }
        assert_intact(&self.world, damage).await
    }
}

async fn assert_intact(world: &AcpcWorld, damage: &str) -> anyhow::Result<()> {
    let mut rows = db::connect(&world.data_dir)
        .await?
        .query("PRAGMA integrity_check", ())
        .await?;
    let report = rows.next().map(|row| row.get::<String>(0));
    assert_eq!(report.transpose()?.as_deref(), Some("ok"), "{damage}");
    Ok(())
}

async fn stored_pieces(world: &AcpcWorld) -> anyhow::Result<i64> {
    db::scalar_count(
        &world.data_dir,
        "SELECT COALESCE(SUM((LENGTH(payload) - LENGTH(REPLACE(payload, '[part ', ''))) / 6), 0) FROM session_events WHERE kind = 'agent_update'",
    )
    .await
}

async fn wait_until_pieces_are_stored(world: &AcpcWorld) -> anyhow::Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(20);
    while stored_pieces(world).await? < PIECES as i64 {
        anyhow::ensure!(
            std::time::Instant::now() < deadline,
            "the answer was not stored"
        );
        sleep(Duration::from_millis(40)).await;
    }
    Ok(())
}

#[tokio::test]
async fn a_database_opens_after_its_newest_changes_were_lost() -> anyhow::Result<()> {
    let app = KilledApp::while_answering().await?;
    app.assert_usable("only killed").await?;
    assert_eq!(stored_pieces(&app.world).await?, PIECES as i64);

    app.restore()?;
    std::fs::remove_file(app.wal())?;
    app.assert_usable("WAL removed").await?;

    for kept_percent in [0, 50, 90] {
        app.restore()?;
        let wal = std::fs::File::options().write(true).open(app.wal())?;
        wal.set_len(wal.metadata()?.len() * kept_percent / 100)?;
        app.assert_usable(&format!("{kept_percent}% of the WAL kept"))
            .await?;
    }

    app.restore()?;
    app.assert_usable("database and WAL from a backup").await?;
    assert_eq!(stored_pieces(&app.world).await?, PIECES as i64);
    Ok(())
}

pub struct AnsweringApp {
    pub world: AcpcWorld,
    app: CliSession,
    release: PathBuf,
}

impl AnsweringApp {
    pub async fn start() -> anyhow::Result<Self> {
        let world = AcpcWorld::new();
        let release = world.path("release-answer");
        let mut scenario = Scenario::v1();
        scenario.prompts = vec![PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                text("first half"),
                Step::WaitFile {
                    path: release.display().to_string(),
                    timeout_ms: Some(30_000),
                },
                text("second half"),
                finish(),
            ],
        }];
        world.seed_fake_harness("running", &scenario);
        let mut command = world.command();
        command
            .current_dir(&world.workspace)
            .args(["--harness", "running", "--prompt", "hello"]);
        let app = CliSession::spawn_command(command)?;
        app.wait_stdout("first half", 1, 20).await?;
        Ok(Self {
            world,
            app,
            release,
        })
    }

    pub async fn finish(self) -> anyhow::Result<AcpcWorld> {
        std::fs::write(&self.release, "release")?;
        let outcome = self.app.wait_exit(30).await?;
        assert!(outcome.success(), "{}", outcome.stderr);
        let stored = db::scalar_count(
            &self.world.data_dir,
            "SELECT COUNT(*) FROM session_events WHERE payload LIKE '%second half%'",
        )
        .await?;
        assert_eq!(stored, 1);
        Ok(self.world)
    }
}

#[tokio::test]
async fn starting_programs_leave_the_files_of_a_running_one_alone() -> anyhow::Result<()> {
    let running = AnsweringApp::start().await?;
    for _ in 0..4 {
        let started = running.world.run(&["harness", "list"], 30).await;
        assert!(started.success(), "{}", started.stderr);
    }
    running.finish().await?;
    Ok(())
}

#[cfg(unix)]
fn lock_like_an_older_version(coordination: &std::fs::File) -> anyhow::Result<()> {
    rustix::fs::fcntl_lock(
        coordination,
        rustix::fs::FlockOperation::NonBlockingLockExclusive,
    )?;
    Ok(())
}

#[cfg(windows)]
fn lock_like_an_older_version(coordination: &std::fs::File) -> anyhow::Result<()> {
    Ok(coordination.try_lock()?)
}

#[tokio::test]
async fn an_older_version_cannot_open_the_database_of_a_running_one() -> anyhow::Result<()> {
    let running = AnsweringApp::start().await?;
    let opening = std::fs::File::open(running.world.data_dir.join("acpc.db-lock"))?;
    assert!(matches!(
        opening.try_lock(),
        Err(std::fs::TryLockError::WouldBlock)
    ));
    let world = running.finish().await?;
    opening.try_lock()?;
    drop(opening);
    assert_intact(&world, "older version kept out").await
}

#[tokio::test]
async fn a_database_in_use_by_an_older_version_is_left_alone() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let started = world.run(&["harness", "list"], 30).await;
    assert!(started.success(), "{}", started.stderr);
    let coordination = world.data_dir.join("acpc.db-tshm");
    let older_version = std::fs::File::create(&coordination)?;
    lock_like_an_older_version(&older_version)?;
    let refused = world.run(&["harness", "list"], 30).await;
    assert!(!refused.success(), "{refused:?}");
    assert!(
        refused.stderr.contains("an older acpc is still using"),
        "{}",
        refused.stderr
    );
    drop(older_version);
    let started = world.run(&["harness", "list"], 30).await;
    assert!(started.success(), "{}", started.stderr);
    assert!(!coordination.exists());
    Ok(())
}
