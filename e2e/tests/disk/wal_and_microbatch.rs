use super::support::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const PIECES: usize = 160;
const PIECE_BYTES: usize = 160 * 1024;

struct WalSampler {
    stop: Arc<AtomicBool>,
    maximum: Arc<AtomicU64>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl WalSampler {
    fn start(world: &AcpcWorld) -> Self {
        let path = world.data_dir.join("acpc.db-wal");
        let stop = Arc::new(AtomicBool::new(false));
        let maximum = Arc::new(AtomicU64::new(0));
        let thread_stop = Arc::clone(&stop);
        let thread_maximum = Arc::clone(&maximum);
        let thread = std::thread::spawn(move || {
            while !thread_stop.load(Ordering::Relaxed) {
                let len = std::fs::metadata(&path).map_or(0, |metadata| metadata.len());
                thread_maximum.fetch_max(len, Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(5));
            }
        });
        Self {
            stop,
            maximum,
            thread: Some(thread),
        }
    }

    fn maximum(&self) -> u64 {
        self.maximum.load(Ordering::Relaxed)
    }
}

impl Drop for WalSampler {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn burst_pieces() -> Vec<String> {
    (0..PIECES)
        .map(|index| format!("WALBURST{index:03}-{}", "x".repeat(PIECE_BYTES)))
        .collect()
}

async fn wait_agent_update_count(world: &AcpcWorld, expected: i64) -> anyhow::Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(60);
    loop {
        let count = db::scalar_count(
            &world.data_dir,
            "SELECT COUNT(*) FROM session_events WHERE kind = 'agent_update' AND payload LIKE '%agent_message_chunk%'",
        )
        .await?;
        if count >= expected {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!("agent update burst committed only {count}/{expected} rows");
        }
        sleep(Duration::from_millis(40)).await;
    }
}

#[tokio::test]
async fn wal_stays_bounded_during_large_burst_and_truncates_on_clean_close() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release = world.path("release-wal-burst");
    let pieces = burst_pieces();
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![PromptScript {
        expect_text: Some("wal burst".into()),
        ack: None,
        steps: vec![
            Step::Chunks {
                pieces: pieces.clone(),
                message_id: None,
            },
            Step::WaitFile {
                path: release.display().to_string(),
                timeout_ms: Some(120_000),
            },
            finish(),
        ],
    }];
    world.seed_fake_harness("wal-burst", &scenario);
    let workspace = world.workspace.display().to_string();
    let mut command = world.command();
    command.current_dir(&world.workspace).args([
        "--harness",
        "wal-burst",
        "--cwd",
        &workspace,
        "--prompt",
        "wal burst",
    ]);
    let sampler = WalSampler::start(&world);
    let process = CliSession::spawn_command(command)?;
    process.wait_stdout("WALBURST", PIECES, 40).await?;
    wait_agent_update_count(&world, PIECES as i64).await?;
    let active_wal = sampler.maximum();
    assert!(
        active_wal <= (PIECES * PIECE_BYTES / 2) as u64,
        "active WAL exceeded the bounded checkpoint ceiling: {active_wal} bytes"
    );
    std::fs::write(&release, "release")?;
    let outcome = process.wait_exit(30).await?;
    assert!(
        outcome.success(),
        "wal burst prompt failed: {}\nstdout bytes: {}",
        outcome.stderr,
        outcome.stdout.len()
    );
    assert_eq!(
        outcome.stdout,
        pieces.concat(),
        "wal burst lost streamed assistant text"
    );
    let closed_wal = wal_len(&world);
    assert!(
        closed_wal <= 64 * 1024,
        "clean close left a large WAL behind: {closed_wal} bytes"
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn non_text_update_burst_is_coalesced_without_loss() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let usage_count = 192usize;
    let mut steps: Vec<Step> = (0..usage_count)
        .map(|index| Step::Usage {
            used: index as u64,
            size: 4096,
            cost: None,
        })
        .collect();
    steps.push(text("usage burst done"));
    steps.push(finish());
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![PromptScript {
        expect_text: Some("usage burst".into()),
        ack: None,
        steps,
    }];
    world.seed_fake_harness("usage-burst", &scenario);
    let completed = world.prompt("usage-burst", "usage burst").await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "usage burst done");
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    for (index, row) in events.iter().enumerate() {
        assert_eq!(
            row["seq"],
            json!(index as i64 + 1),
            "usage burst replay broke the contiguous sequence"
        );
    }
    let usage_rows = events
        .iter()
        .filter(|row| {
            row["kind"] == "agent_update" && row["update"]["sessionUpdate"] == "usage_update"
        })
        .count();
    assert_eq!(
        usage_rows, usage_count,
        "coalesced non-text burst lost usage events: {events:?}"
    );
    assert_eq!(
        events.last().expect("events")["kind"],
        json!("prompt_finished"),
        "usage burst did not commit its finishing boundary"
    );
    let closed_wal = wal_len(&world);
    assert!(
        closed_wal <= 64 * 1024,
        "usage burst clean close left a large WAL behind: {closed_wal} bytes"
    );
    world.assert_clean_fixture();
    Ok(())
}
