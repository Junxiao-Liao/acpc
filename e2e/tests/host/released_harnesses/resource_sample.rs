use acpc_e2e::failure_details::{ShownAsyncCommand, ShownCommand};
use acpc_e2e::waiting::LONGEST_WAIT;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use acpc_e2e::process::CliSession;
use acpc_e2e::process_control::{process_start_time, process_tree};
use acpc_e2e::resolve_acpc_bin;
use anyhow::{Context, ensure};
use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::routing::post;
use axum::{Json, Router};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::Digest;
use tokio::process::Command;
use tokio::sync::Notify;
use tokio::task::JoinHandle;
use tokio::time::timeout;

const TRIALS: usize = 3;
const WINDOW: Duration = Duration::from_millis(250);
const SAMPLE_INTERVAL: Duration = Duration::from_millis(10);
const PROMPT: &str = "acpc fixture first prompt";
const REPLY: &str = "first fixture reply";
const MODEL: &str = "acpcfixture/fixture-model";
const NATIVE_MODEL: &str = "fixture-model";

#[derive(Clone, Copy)]
enum HarnessKind {
    Codex,
    Lh,
}

impl HarnessKind {
    fn id(self) -> &'static str {
        match self {
            Self::Codex => "codex",
            Self::Lh => "lh",
        }
    }

    fn process_name(self) -> &'static str {
        match self {
            Self::Codex => "codex-acp",
            Self::Lh => "lh",
        }
    }

    fn provider_path(self) -> &'static str {
        match self {
            Self::Codex => "/v1/responses",
            Self::Lh => "/chat/completions",
        }
    }
}

struct ProviderState {
    kind: HarnessKind,
    seen: Notify,
    release: Notify,
}

struct ProviderFixture {
    base_url: String,
    state: Arc<ProviderState>,
    task: JoinHandle<()>,
}

impl Drop for ProviderFixture {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn codex_response(reply: &str) -> String {
    let response = "resp_fixture_resource";
    let item = "msg_fixture_resource";
    let events = [
        json!({"type":"response.created","response":{"id":response}}),
        json!({"type":"response.output_item.added","item":{"id":item,"type":"message","role":"assistant","content":[]}}),
        json!({"type":"response.output_text.delta","delta":reply,"item_id":item,"output_index":0,"content_index":0}),
        json!({"type":"response.output_item.done","item":{"id":item,"type":"message","role":"assistant","content":[{"type":"output_text","text":reply}]}}),
        json!({"type":"response.completed","response":{"id":response,"usage":{"input_tokens":0,"input_tokens_details":null,"output_tokens":0,"output_tokens_details":null,"total_tokens":0}}}),
    ];
    events
        .iter()
        .map(|event| {
            format!(
                "event: {}\ndata: {}\n\n",
                event["type"].as_str().unwrap_or_default(),
                event
            )
        })
        .collect()
}

fn lh_response(reply: &str) -> String {
    let first = json!({"choices":[{"delta":{"content":reply},"finish_reason":null}]});
    let last = json!({"choices":[{"delta":{},"finish_reason":"stop"}],"usage":{"prompt_tokens":10,"completion_tokens":4}});
    format!("data: {first}\n\ndata: {last}\n\ndata: [DONE]\n\n")
}

async fn provider_response(
    State(state): State<Arc<ProviderState>>,
    Json(payload): Json<Value>,
) -> Result<([(header::HeaderName, &'static str); 1], String), StatusCode> {
    if !payload.to_string().contains(PROMPT) {
        return Err(StatusCode::BAD_REQUEST);
    }
    if matches!(state.kind, HarnessKind::Lh)
        && (payload["model"] != NATIVE_MODEL || payload["stream"] != true)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    state.seen.notify_one();
    if timeout(LONGEST_WAIT, state.release.notified())
        .await
        .is_err()
    {
        return Err(StatusCode::SERVICE_UNAVAILABLE);
    }
    let body = match state.kind {
        HarnessKind::Codex => codex_response(REPLY),
        HarnessKind::Lh => lh_response(REPLY),
    };
    Ok(([(header::CONTENT_TYPE, "text/event-stream")], body))
}

async fn start_provider(kind: HarnessKind) -> anyhow::Result<ProviderFixture> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0)).await?;
    let port = listener.local_addr()?.port();
    let state = Arc::new(ProviderState {
        kind,
        seen: Notify::new(),
        release: Notify::new(),
    });
    let router = Router::new()
        .route(kind.provider_path(), post(provider_response))
        .with_state(Arc::clone(&state));
    let task = tokio::spawn(async move {
        let _ = axum::serve(listener, router).await;
    });
    Ok(ProviderFixture {
        base_url: format!("http://127.0.0.1:{port}"),
        state,
        task,
    })
}

async fn run_success(command: &mut Command, label: &str) -> anyhow::Result<()> {
    let output = command.shown_output().await?;
    ensure!(
        output.status.success(),
        "{label} failed: stdout={} stderr={}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn clean_command(command: &mut Command, home: &Path, path: &OsString) {
    command
        .env_clear()
        .env("PATH", path)
        .env("HOME", home)
        .kill_on_drop(true);
}

fn configure_codex(codex_home: &Path, base_url: &str) -> anyhow::Result<()> {
    fs::create_dir(codex_home)?;
    fs::write(
        codex_home.join("config.toml"),
        format!(
            r#"model = "gpt-5.4"
model_provider = "fixture"
approval_policy = "never"
sandbox_mode = "read-only"
web_search = "disabled"
check_for_update_on_startup = false

[analytics]
enabled = false

[model_providers.fixture]
name = "Fixture"
base_url = "{base_url}/v1"
wire_api = "responses"
"#
        ),
    )?;
    Ok(())
}

async fn install_lh_provider(
    lh: &Path,
    root: &Path,
    workspace: &Path,
    home: &Path,
    path: &OsString,
    base_url: &str,
) -> anyhow::Result<()> {
    let extension = root.join("fixture-provider");
    fs::create_dir(&extension)?;
    fs::write(extension.join("main.lua"), "")?;
    fs::write(
        extension.join("extension.toml"),
        format!(
            r#"name = "acpcfixture"
version = "0.1.0"
entry = "main.lua"
kinds = []

[provider]
id = "acpcfixture"
base_url = "{base_url}"
format = "chat-completions"

[provider.auth]
kind = "none"

[[provider.models]]
id = "{NATIVE_MODEL}"
context_window = 32768
input_image = false
"#
        ),
    )?;
    let mut install = Command::new(lh);
    clean_command(&mut install, home, path);
    install
        .arg("install")
        .arg(&extension)
        .current_dir(workspace);
    run_success(&mut install, "lh fixture provider install").await
}

async fn seed_harness(
    acpc: &Path,
    data: &Path,
    id: &str,
    binary: &Path,
    args: &[&str],
    env: &[(String, String)],
) -> anyhow::Result<()> {
    let mut command = Command::new(acpc);
    command
        .arg("--data-dir")
        .arg(data)
        .args(["harness", "add", id])
        .arg(binary);
    for arg in args {
        command.arg("--arg").arg(arg);
    }
    for (key, value) in env {
        command.arg("--env").arg(format!("{key}={value}"));
    }
    command.arg("--default");
    run_success(&mut command, "resource fixture harness registration").await
}

struct TrialFixture {
    _root: tempfile::TempDir,
    home: PathBuf,
    workspace: PathBuf,
    data: PathBuf,
}

async fn prepare_trial(
    acpc: &Path,
    harness: HarnessKind,
    binary: &Path,
    base_url: &str,
    path: &OsString,
) -> anyhow::Result<TrialFixture> {
    let root = acpc_e2e::temporary_folder()?;
    let home = root.path().join("home");
    let workspace = root.path().join("workspace");
    let data = root.path().join("data");
    fs::create_dir(&home)?;
    fs::create_dir(&workspace)?;
    fs::create_dir(&data)?;
    let mut git = Command::new("git");
    clean_command(&mut git, &home, path);
    git.args(["init", "-q"]).current_dir(&workspace);
    run_success(&mut git, "resource fixture Git init").await?;
    match harness {
        HarnessKind::Codex => {
            let codex_home = root.path().join("codex");
            configure_codex(&codex_home, base_url)?;
            seed_harness(
                acpc,
                &data,
                "codex",
                binary,
                &[],
                &[
                    ("HOME".into(), home.display().to_string()),
                    ("CODEX_HOME".into(), codex_home.display().to_string()),
                ],
            )
            .await?;
        }
        HarnessKind::Lh => {
            install_lh_provider(binary, root.path(), &workspace, &home, path, base_url).await?;
            seed_harness(
                acpc,
                &data,
                "lh",
                binary,
                &["acp"],
                &[("HOME".into(), home.display().to_string())],
            )
            .await?;
        }
    }
    Ok(TrialFixture {
        _root: root,
        home,
        workspace,
        data,
    })
}

#[derive(Debug, Serialize)]
struct ProcessRow {
    pid: u32,
    start_time_seconds: u64,
    name: String,
    rss_kib: u64,
}

#[derive(Debug, Serialize)]
struct SampleRow {
    offset_ms: f64,
    rss_kib: u64,
    processes: Vec<ProcessRow>,
}

fn process_sample(root: u32) -> anyhow::Result<(u64, Vec<ProcessRow>)> {
    let tree = process_tree(root);
    ensure!(
        tree.iter().any(|process| process.pid == root),
        "acpc root process missing from sample"
    );
    let rows: Vec<_> = tree
        .into_iter()
        .map(|process| ProcessRow {
            pid: process.pid,
            start_time_seconds: process.start_time,
            name: process.name,
            rss_kib: process.rss_bytes / 1024,
        })
        .collect();
    Ok((rows.iter().map(|row| row.rss_kib).sum(), rows))
}

async fn sample_window(root: u32) -> anyhow::Result<Vec<SampleRow>> {
    let started = Instant::now();
    let mut rows = Vec::new();
    loop {
        let offset = started.elapsed();
        if !rows.is_empty() && offset >= WINDOW {
            return Ok(rows);
        }
        let (rss_kib, processes) = process_sample(root)?;
        rows.push(SampleRow {
            offset_ms: offset.as_secs_f64() * 1000.0,
            rss_kib,
            processes,
        });
        tokio::time::sleep(SAMPLE_INTERVAL).await;
    }
}

fn median(mut values: Vec<f64>) -> f64 {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    if values.len() % 2 == 1 {
        values[middle]
    } else {
        (values[middle - 1] + values[middle]) / 2.0
    }
}

fn validate_samples(rows: &[SampleRow], process_name: &str, root: u32) -> anyhow::Result<()> {
    ensure!(!rows.is_empty(), "empty resource sample window");
    for row in rows {
        ensure!(
            row.processes
                .iter()
                .any(|process| process.pid != root && process.name == process_name),
            "harness process {process_name} missing from sample row {row:?}"
        );
    }
    Ok(())
}

fn validate_cleanup(rows: &[&[SampleRow]]) -> anyhow::Result<()> {
    let mut observed = BTreeMap::new();
    for row in rows
        .iter()
        .flat_map(|rows| rows.iter())
        .flat_map(|row| &row.processes)
    {
        observed.entry(row.pid).or_insert(row.start_time_seconds);
    }
    for (pid, started) in observed {
        if let Some(current) = process_start_time(pid) {
            ensure!(
                current != started,
                "process {pid} remained after acpc exited"
            );
        }
    }
    Ok(())
}

#[derive(Serialize)]
struct TrialReport {
    trial: usize,
    startup_ms: f64,
    idle: Vec<SampleRow>,
    active_provider_wait: Vec<SampleRow>,
    idle_median_rss_kib: f64,
    active_provider_wait_peak_rss_kib: u64,
}

async fn trial(
    acpc: &Path,
    binary: &Path,
    harness: HarnessKind,
    number: usize,
    path: &OsString,
) -> anyhow::Result<TrialReport> {
    let provider = start_provider(harness).await?;
    let fixture = prepare_trial(acpc, harness, binary, &provider.base_url, path).await?;
    let mut command = Command::new(acpc);
    clean_command(&mut command, &fixture.home, path);
    command
        .arg("--data-dir")
        .arg(&fixture.data)
        .args(["--harness", harness.id(), "--cwd"])
        .arg(&fixture.workspace)
        .current_dir(&fixture.workspace);
    if matches!(harness, HarnessKind::Lh) {
        command.arg("--model").arg(MODEL);
    }
    let started = Instant::now();
    let mut session = CliSession::spawn_command(command)?;
    session.wait_session_id(30).await?;
    let startup = started.elapsed();
    let idle = sample_window(session.pid()).await?;
    session.send_line(PROMPT).await?;
    timeout(LONGEST_WAIT, provider.state.seen.notified())
        .await
        .context("provider did not receive the resource-sample prompt")?;
    let active = sample_window(session.pid()).await?;
    provider.state.release.notify_one();
    let root_pid = session.pid();
    let outcome = session.wait_exit(30).await?;
    validate_samples(&idle, harness.process_name(), root_pid)?;
    validate_samples(&active, harness.process_name(), root_pid)?;
    validate_cleanup(&[&idle, &active])?;
    ensure!(
        outcome.success() && outcome.stdout == REPLY,
        "resource sample turn failed: stdout={:?} stderr={:?}",
        outcome.stdout,
        outcome.stderr
    );
    let idle_median = median(idle.iter().map(|row| row.rss_kib as f64).collect());
    let active_peak = active
        .iter()
        .map(|row| row.rss_kib)
        .max()
        .context("empty active sample")?;
    Ok(TrialReport {
        trial: number,
        startup_ms: startup.as_secs_f64() * 1000.0,
        idle,
        active_provider_wait: active,
        idle_median_rss_kib: idle_median,
        active_provider_wait_peak_rss_kib: active_peak,
    })
}

fn sha256(path: &Path) -> anyhow::Result<String> {
    Ok(format!("{:x}", sha2::Sha256::digest(fs::read(path)?)))
}

fn summary(samples: &[TrialReport], key: fn(&TrialReport) -> f64) -> Value {
    let values: Vec<f64> = samples.iter().map(key).collect();
    json!({
        "min": values.iter().copied().fold(f64::INFINITY, f64::min),
        "median": median(values.clone()),
        "max": values.iter().copied().fold(f64::NEG_INFINITY, f64::max),
    })
}

fn cpu_info() -> Value {
    let output = std::process::Command::new("lscpu").arg("-J").shown_output();
    output
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| serde_json::from_slice(&output.stdout).ok())
        .unwrap_or_else(|| json!({}))
}

#[expect(
    clippy::print_stdout,
    reason = "the sampler reports its medians to the person who runs it"
)]
fn print_summaries(report: &Value) -> anyhow::Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(&json!({
            "codex": report["scenarios"]["codex"]["summary"],
            "lh": report["scenarios"]["lh"]["summary"],
        }))?
    );
    Ok(())
}

#[tokio::test]
#[ignore = "requires ACPC_CODEX_BIN, ACPC_LH_BIN, and ACPC_RESOURCE_OUTPUT"]
async fn sample_released_harness_process_trees() -> anyhow::Result<()> {
    let acpc = std::env::var_os("ACPC_RESOURCE_ACPC")
        .map_or_else(resolve_acpc_bin, PathBuf::from)
        .canonicalize()?;
    let codex = PathBuf::from(std::env::var_os("ACPC_CODEX_BIN").context("set ACPC_CODEX_BIN")?)
        .canonicalize()?;
    let lh = PathBuf::from(std::env::var_os("ACPC_LH_BIN").context("set ACPC_LH_BIN")?)
        .canonicalize()?;
    let output = PathBuf::from(
        std::env::var_os("ACPC_RESOURCE_OUTPUT").context("set ACPC_RESOURCE_OUTPUT")?,
    );
    let path = std::env::var_os("PATH").context("PATH unavailable")?;
    let mut codex_trials = Vec::new();
    let mut lh_trials = Vec::new();
    for number in 1..=TRIALS {
        codex_trials.push(trial(&acpc, &codex, HarnessKind::Codex, number, &path).await?);
        lh_trials.push(trial(&acpc, &lh, HarnessKind::Lh, number, &path).await?);
    }
    let scenarios = json!({
        "codex": {
            "binary": "codex-acp 0.16.0",
            "acp_version": 1,
            "provider": "Responses",
            "summary": {
                "startup_ms": summary(&codex_trials, |row| row.startup_ms),
                "idle_median_rss_kib": summary(&codex_trials, |row| row.idle_median_rss_kib),
                "active_provider_wait_peak_rss_kib": summary(&codex_trials, |row| row.active_provider_wait_peak_rss_kib as f64),
            },
            "trials": codex_trials,
        },
        "lh": {
            "binary": "lh 0.7.0",
            "acp_version": 2,
            "provider": "Chat Completions",
            "summary": {
                "startup_ms": summary(&lh_trials, |row| row.startup_ms),
                "idle_median_rss_kib": summary(&lh_trials, |row| row.idle_median_rss_kib),
                "active_provider_wait_peak_rss_kib": summary(&lh_trials, |row| row.active_provider_wait_peak_rss_kib as f64),
            },
            "trials": lh_trials,
        }
    });
    let report = json!({
        "scenario": "interactive acpc over stdio, one loopback turn per trial",
        "machine": {
            "platform": sysinfo::System::long_os_version().unwrap_or_else(|| std::env::consts::OS.into()),
            "cpu": cpu_info(),
            "logical_cpus": std::thread::available_parallelism().map(std::num::NonZero::get).ok(),
        },
        "sha256": {
            "acpc": sha256(&acpc)?,
            "codex-acp": sha256(&codex)?,
            "lh": sha256(&lh)?,
        },
        "window_ms": WINDOW.as_secs_f64() * 1000.0,
        "target_sample_interval_ms": SAMPLE_INTERVAL.as_secs_f64() * 1000.0,
        "scenarios": scenarios,
    });
    if let Some(parent) = output.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    fs::write(&output, serde_json::to_string_pretty(&report)? + "\n")?;
    print_summaries(&report)?;
    Ok(())
}
