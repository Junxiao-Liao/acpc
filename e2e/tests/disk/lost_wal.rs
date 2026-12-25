use super::support::*;
use acpc_e2e::process_control::kill_process;

const DATABASE_FILES: [&str; 3] = ["acpc.db", "acpc.db-wal", "acpc.db-tshm"];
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

    fn age_as_if_the_machine_had_restarted(&self) -> anyhow::Result<()> {
        for (path, _) in &self.files {
            std::fs::File::options()
                .write(true)
                .open(path)?
                .set_modified(UNIX_EPOCH + Duration::from_secs(1))?;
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
        let mut rows = db::connect(&self.world.data_dir)
            .await?
            .query("PRAGMA integrity_check", ())
            .await?;
        let report = rows.next().await?.map(|row| row.get::<String>(0));
        assert_eq!(report.transpose()?.as_deref(), Some("ok"), "{damage}");
        Ok(())
    }
}

async fn stored_pieces(world: &AcpcWorld) -> anyhow::Result<i64> {
    db::scalar_count(
        &world.data_dir,
        "SELECT COUNT(*) FROM session_events WHERE kind = 'agent_update' AND payload LIKE '%[part %'",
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
        app.age_as_if_the_machine_had_restarted()?;
        app.assert_usable(&format!("{kept_percent}% of the WAL kept"))
            .await?;
    }
    Ok(())
}

#[tokio::test]
async fn starting_programs_leave_the_files_of_a_running_one_alone() -> anyhow::Result<()> {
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
    for _ in 0..4 {
        let started = world.run(&["harness", "list"], 30).await;
        assert!(started.success(), "{}", started.stderr);
    }
    std::fs::write(&release, "release")?;
    let outcome = app.wait_exit(30).await?;
    assert!(outcome.success(), "{}", outcome.stderr);
    assert_eq!(
        db::scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM session_events WHERE payload LIKE '%second half%'"
        )
        .await?,
        1
    );
    Ok(())
}
