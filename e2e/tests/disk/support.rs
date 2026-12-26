pub use std::path::{Path, PathBuf};
pub use std::time::{Duration, SystemTime, UNIX_EPOCH};

pub use acpc_e2e::acpc_world::{AcpcWorld, run_capture};
pub use acpc_e2e::db_fixtures as db;
pub use acpc_e2e::fake_acp_spec::{AttachScript, PromptScript, Scenario, Step, finish, text};
pub use acpc_e2e::host_client::{HostClient, launch_host, launch_host_with_env};
pub use acpc_e2e::process::CliSession;
pub use acpc_e2e::resolve_acpc_bin;
pub use serde_json::{Value, json};
pub use tokio::time::sleep;
pub use uuid::Uuid;

pub fn simple_scenario(answer: &str) -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text(answer), finish()],
    }];
    scenario
}

pub fn wire_files(world: &AcpcWorld) -> anyhow::Result<Vec<PathBuf>> {
    let directory = world.data_dir.join("logs");
    if !directory.exists() {
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        let path = entry?.path();
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("acp-wire-") && name.ends_with(".jsonl"))
        {
            files.push(path);
        }
    }
    Ok(files)
}

pub fn wire_total_bytes(files: &[PathBuf]) -> anyhow::Result<u64> {
    let mut total = 0;
    for path in files {
        total += std::fs::metadata(path)?.len();
    }
    Ok(total)
}

pub async fn run_traced_prompt(
    world: &AcpcWorld,
    harness: &str,
    prompt: &str,
) -> anyhow::Result<()> {
    let completed = world.prompt_extra(harness, prompt, &["--trace-acp"]).await;
    assert!(
        completed.success(),
        "traced prompt failed: {}\nstdout: {}",
        completed.stderr,
        completed.stdout
    );
    Ok(())
}

pub fn assert_new_wire_frames(world: &AcpcWorld) -> anyhow::Result<()> {
    let mut frames = Vec::new();
    for path in wire_files(world)? {
        if let Ok(text) = std::fs::read_to_string(&path) {
            for line in text.lines().filter(|line| !line.trim().is_empty()) {
                if let Ok(row) = serde_json::from_str::<Value>(line) {
                    frames.push(row);
                }
            }
        }
    }
    assert!(
        frames
            .iter()
            .any(|row| { row["direction"] == "out" && row["frame"]["method"] == "session/prompt" }),
        "newest wire trace frames missing: {frames:?}"
    );
    Ok(())
}

pub fn now_ms() -> anyhow::Result<i64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis() as i64)
}

pub async fn wait_for_condition(
    timeout_secs: u64,
    description: &str,
    mut condition: impl FnMut() -> anyhow::Result<bool>,
) -> anyhow::Result<()> {
    let deadline = std::time::Instant::now() + Duration::from_secs(timeout_secs);
    loop {
        if condition()? {
            return Ok(());
        }
        if std::time::Instant::now() >= deadline {
            anyhow::bail!("timed out waiting for {description}");
        }
        sleep(Duration::from_millis(40)).await;
    }
}

pub fn wal_len(world: &AcpcWorld) -> u64 {
    std::fs::metadata(world.data_dir.join("acpc.db-wal")).map_or(0, |metadata| metadata.len())
}

pub async fn limits(world: &AcpcWorld, arguments: &[&str]) -> String {
    let arguments = [&["config", "storage"], arguments].concat();
    let shown = world.run(&arguments, 15).await;
    assert!(
        shown.success(),
        "config storage failed: {}\n{}",
        shown.stderr,
        shown.stdout
    );
    shown.stdout
}
