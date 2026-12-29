use std::fs;
use std::io::Write;
use std::path::PathBuf;

use acpc_e2e::acpc_world::{AcpcWorld, Completed, parse_jsonl};
use acpc_e2e::fake_acp_spec::{PromptScript, RpcErrorSpec, Scenario, Step, finish, text};
use serde_json::json;

const HARNESS: &str = "diag";
const TASK: &str = "diagnostic task";
const CRASH_DETAIL: &str = "diagnostic startup failure detail";
const FIXTURE_TOKEN: &str = "diagtokfixture987654321";
const STRUCTURED_SECRET: &str = "fixture-private-field-value";

fn clean_scenario() -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.prompts = vec![PromptScript {
        expect_text: Some(TASK.into()),
        ack: None,
        steps: vec![text("clean answer"), finish()],
    }];
    scenario
}

fn failed_startup(tail: &[Step]) -> Scenario {
    let mut scenario = Scenario::v1();
    scenario.startup = vec![Step::Stderr {
        text: format!("{CRASH_DETAIL}\nauthorization bearer {FIXTURE_TOKEN}"),
    }];
    scenario.startup.extend_from_slice(tail);
    scenario
}

fn log_files(world: &AcpcWorld) -> std::io::Result<Vec<PathBuf>> {
    let dir = world.data_dir.join("logs");
    if !dir.exists() {
        return Ok(Vec::new());
    }
    fs::read_dir(dir)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect()
}

fn assert_failed_with_detail(completed: &Completed, detail: &str) {
    assert!(!completed.success(), "unexpected success: {completed:?}");
    let surface = format!("{}{}", completed.stdout, completed.stderr);
    assert!(
        surface.contains(detail),
        "missing failure detail: {surface}"
    );
    assert!(
        !surface.contains(FIXTURE_TOKEN),
        "fixture credential leaked to CLI output"
    );
}

async fn assert_startup_failure(scenario: &Scenario) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness(HARNESS, scenario);
    let completed = world.prompt(HARNESS, TASK).await;
    assert_failed_with_detail(&completed, CRASH_DETAIL);
    let log = fs::read_to_string(world.data_dir.join("logs/errors.jsonl"))?;
    assert!(
        log.contains(CRASH_DETAIL),
        "startup stderr tail missing from error log: {log}"
    );
    assert!(
        !log.contains(FIXTURE_TOKEN),
        "fixture credential leaked to error log"
    );
    assert!(
        parse_jsonl(&log).iter().any(|row| {
            row["level"] == "error"
                && row["component"]
                    .as_str()
                    .is_some_and(|name| !name.is_empty())
        }),
        "missing structured error entry: {log}"
    );
    Ok(())
}

#[tokio::test]
async fn healthy_harness_does_not_write_logs() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness(HARNESS, &clean_scenario());
    let completed = world.prompt(HARNESS, TASK).await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "clean answer");
    let logs = log_files(&world)?;
    assert!(logs.is_empty(), "healthy run created logs: {logs:?}");
    Ok(())
}

#[tokio::test]
async fn startup_crash_captures_and_redacts_stderr() -> anyhow::Result<()> {
    assert_startup_failure(&failed_startup(&[Step::Exit { code: 1 }])).await
}

#[cfg(unix)]
#[tokio::test]
async fn stdout_closed_before_harness_exit_still_surfaces_stderr() -> anyhow::Result<()> {
    assert_startup_failure(&failed_startup(&[
        Step::CloseStdout,
        Step::Delay { ms: 5_000 },
        Step::Exit { code: 1 },
    ]))
    .await
}

#[tokio::test]
async fn rpc_error_preserves_safe_details_and_redacts_credentials() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = Scenario::v1();
    scenario.session_new_stderr =
        vec![format!("diag session setup failure bearer {FIXTURE_TOKEN}")];
    scenario.session_new_error = Some(RpcErrorSpec {
        code: -32602,
        message: format!("Invalid params; bearer {FIXTURE_TOKEN}"),
        data: Some(
            json!({"detail": "diag failure detail", "nested": {"authorization": STRUCTURED_SECRET}}),
        ),
    });
    world.seed_fake_harness(HARNESS, &scenario);
    let completed = world.prompt(HARNESS, TASK).await;
    assert_failed_with_detail(&completed, "diag failure detail");
    assert_failed_with_detail(&completed, "diag session setup failure");
    assert!(
        !completed.stderr.contains(STRUCTURED_SECRET)
            && !completed.stdout.contains(STRUCTURED_SECRET),
        "sensitive JSON field leaked to CLI output"
    );
    let log = fs::read_to_string(world.data_dir.join("logs/errors.jsonl"))?;
    assert!(
        !log.contains(FIXTURE_TOKEN),
        "fixture credential leaked to error log"
    );
    assert!(
        !log.contains(STRUCTURED_SECRET),
        "sensitive JSON field leaked to error log"
    );
    let rows = parse_jsonl(&log);
    let entry = rows
        .iter()
        .find(|row| row["event"] == "rpc_error")
        .expect("rpc_error log entry");
    assert_eq!(entry["harness_id"], HARNESS, "{entry}");
    assert!(entry["session_id"].is_string(), "{entry}");
    let details = entry["details"].to_string();
    assert!(
        details.contains("-32602") && details.contains("diag failure detail"),
        "missing structured RPC details: {entry}"
    );
    Ok(())
}

#[tokio::test]
async fn opt_in_acp_trace_records_both_directions() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness(HARNESS, &clean_scenario());
    let verbose_log = world.path("verbose.jsonl");
    let completed = world
        .prompt_extra(
            HARNESS,
            TASK,
            &[
                "--trace-acp",
                "--log-file",
                verbose_log.to_str().expect("UTF-8 log path"),
            ],
        )
        .await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, "clean answer");
    let mut frames = Vec::new();
    for path in log_files(&world)? {
        if path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("acp-wire-") && name.ends_with(".jsonl"))
        {
            frames.extend(parse_jsonl(&fs::read_to_string(path)?));
        }
    }
    for method in ["session/new", "session/prompt"] {
        assert!(
            frames
                .iter()
                .any(|row| row["direction"] == "out" && row["frame"]["method"] == method),
            "no outgoing {method}: {frames:?}"
        );
    }
    assert!(
        frames
            .iter()
            .any(|row| row["direction"] == "in" && row["frame"].get("result").is_some()),
        "no incoming RPC result: {frames:?}"
    );
    Ok(())
}

#[tokio::test]
async fn repeated_failures_rotate_error_logs() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness(HARNESS, &failed_startup(&[Step::Exit { code: 1 }]));
    let completed = world.prompt(HARNESS, TASK).await;
    assert_failed_with_detail(&completed, CRASH_DETAIL);
    let earlier = json!({"message": "x".repeat(1000)}).to_string() + "\n";
    fs::OpenOptions::new()
        .append(true)
        .open(world.data_dir.join("logs/errors.jsonl"))?
        .write_all(earlier.repeat(2 * 1024 * 1024 / earlier.len()).as_bytes())?;
    let completed = world.prompt(HARNESS, TASK).await;
    assert_failed_with_detail(&completed, CRASH_DETAIL);
    let files = log_files(&world)?;
    assert!(
        files.iter().any(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| {
                    name.starts_with("errors.")
                        && name.ends_with(".jsonl")
                        && name != "errors.jsonl"
                })
        }),
        "error log did not rotate: {files:?}"
    );
    let logs = world.data_dir.join("logs");
    let active = logs.join("errors.jsonl");
    let metadata = fs::metadata(&active)?;
    assert!(
        (1..=16 * 1024).contains(&metadata.len()),
        "active error log exceeds the tolerated cap: {}",
        metadata.len()
    );
    assert!(!fs::read_to_string(&active)?.contains(FIXTURE_TOKEN));
    assert_private_logs(&fs::metadata(&logs)?, &metadata);
    Ok(())
}

#[cfg(unix)]
fn assert_private_logs(directory: &fs::Metadata, active: &fs::Metadata) {
    use std::os::unix::fs::PermissionsExt;

    assert_eq!(active.permissions().mode() & 0o777, 0o600);
    assert_eq!(directory.permissions().mode() & 0o777, 0o700);
}

#[cfg(not(unix))]
fn assert_private_logs(_directory: &fs::Metadata, _active: &fs::Metadata) {}
