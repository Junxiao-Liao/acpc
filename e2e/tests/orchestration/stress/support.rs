pub use acpc_core::LocalEventStore;
pub use acpc_e2e::orchestration_support::{
    assert_logs_clean, offer_native_auto_mode, orchestration_capability_scenario,
    orchestration_scenario, read_jsonl, role_paths,
};
pub use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed, run_capture},
    fake_acp_spec::{
        ExtractPromptStep, FakeVersion, McpCallStep, PermissionStep, PromptScript, Scenario, Step,
        VarExtraction, finish, text,
    },
    interactive::wait_for_file,
    process::{CliSession, wait_for_pid_exit},
    process_alive,
    waiting::at_least_the_longest_wait,
};
pub use acpc_protocol::orchestration::{
    AssignmentOutcomeStatus, DelegateOutput, SubagentOutcome, SubagentReview,
};
pub use anyhow::Context;
pub use serde::Deserialize;
pub use serde_json::{Value, json};
pub use std::path::Path;
pub const ROOT: &str = "orchestrate the stress fixture";
pub const MIDDLE_ROOT: &str = "coordinate the nested stress fixture";
pub const MIDDLE_FINAL: &str = "lead survived the middle crash";
pub const SCAVENGE_ROOT: &str = "hold the scavenging fixture open";
pub const REVIEW_TASKS: [&str; 3] = ["reviewtask1", "reviewtask2", "reviewtask3"];
pub const STREAM_TASKS: [&str; 5] = [
    "streamtask1",
    "streamtask2",
    "streamtask3",
    "streamtask4",
    "streamtask5",
];
pub const CANCEL_JOINS: [&str; 3] = ["cancel_join_a", "cancel_join_b", "cancel_join_c"];
#[derive(Debug, Deserialize)]
pub struct Join {
    pub outcomes: Vec<SubagentOutcome>,
    pub reviews: Vec<SubagentReview>,
    pub complete: bool,
}
pub fn wp(world: &AcpcWorld, name: &str) -> String {
    world.path(name).display().to_string()
}
pub fn script(expected: Option<&str>, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: expected.map(str::to_owned),
        ack: None,
        steps,
    }
}
pub fn record<'a>(rows: &'a [Value], kind: &str) -> anyhow::Result<&'a Value> {
    let mut matching = rows.iter().filter(|row| row["kind"] == kind);
    let first = matching
        .next()
        .with_context(|| format!("missing fixture record {kind}"))?;
    assert!(
        matching.next().is_none(),
        "duplicate fixture record for {kind}: {rows:?}"
    );
    Ok(first)
}
pub fn capture_join(kind: &str) -> Vec<Step> {
    vec![
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/".into(),
            save_as: "join".into(),
        }),
        Step::Record {
            kind: kind.into(),
            data: json!({"payload":"{{var:join}}"}),
        },
    ]
}
pub fn tmp_leftovers(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map_or(Vec::new(), |entries| {
        entries
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect()
    })
}
pub fn mcp(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: tool.into(),
        arguments,
        record_as: Some(record_as.into()),
        ..McpCallStep::default()
    })
}
pub fn live_environ_pids(needle: &str) -> Vec<u32> {
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter_map(|entry| entry.file_name().to_string_lossy().parse::<u32>().ok())
        .filter(|pid| *pid != std::process::id())
        .filter(|pid| {
            std::fs::read(format!("/proc/{pid}/environ")).is_ok_and(|environ| {
                environ
                    .windows(needle.len())
                    .any(|window| window == needle.as_bytes())
            })
        })
        .collect()
}
pub async fn wait_no_environ_pids(needle: &str, timeout_secs: u64) -> Vec<u32> {
    let deadline = std::time::Instant::now() + at_least_the_longest_wait(timeout_secs);
    loop {
        let pids = live_environ_pids(needle);
        if pids.is_empty() || std::time::Instant::now() >= deadline {
            return pids;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
}
pub fn worker_pids(rows: &[Value]) -> Vec<u32> {
    let mut pids: Vec<u32> = rows
        .iter()
        .filter(|row| row["kind"] == "prompt")
        .filter_map(|row| row["pid"].as_u64().map(|pid| pid as u32))
        .collect();
    pids.sort_unstable();
    pids.dedup();
    pids
}
pub fn terminal_subagent_updates(events: &[Value]) -> Vec<&Value> {
    events
        .iter()
        .filter(|event| {
            event["kind"] == "orchestration_update"
                && event["update"]["sessionUpdate"] == "subagent_update"
                && event["update"]["state"]["stopReason"].is_string()
        })
        .map(|event| &event["update"])
        .collect()
}
pub async fn assert_reaped(world: &AcpcWorld, tmp_dir: &Path) {
    let orphans = wait_no_environ_pids(&wp(world, "worker.jsonl"), 5).await;
    assert!(
        orphans.is_empty(),
        "orphaned harness processes survived: {orphans:?}"
    );
    let leftovers = tmp_leftovers(tmp_dir);
    assert!(
        leftovers.is_empty(),
        "socket and shim temp artifacts leaked: {leftovers:?}"
    );
}
pub fn read_pid(path: &Path) -> anyhow::Result<u32> {
    let text = std::fs::read_to_string(path)
        .with_context(|| format!("missing pid file {}", path.display()))?;
    text.trim()
        .parse::<u32>()
        .with_context(|| format!("invalid pid file contents {text:?}"))
}
pub async fn auto_mode(world: &AcpcWorld) -> anyhow::Result<()> {
    let store = LocalEventStore::open(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    "auto".clone_into(&mut settings.approval_mode);
    store.save_settings(&settings).await?;
    Ok(())
}
