use acpc_e2e::waiting::{LONGEST_WAIT, at_least_the_longest_wait, wait_until};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::time::Duration;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Scenario, Step, finish, text};
use acpc_e2e::host_client::{HostClient, HostResponse, launch_host};
use acpc_e2e::process::fd_count;
use anyhow::{Context, ensure};
use serde_json::{Value, json};
use tokio::task::JoinHandle;
use tokio::time::{sleep, timeout};

const SESSIONS: usize = 20;
const WARMUP_SESSIONS: usize = 2;
const ALLOWED_GROWTH: usize = if cfg!(windows) {
    (SESSIONS - WARMUP_SESSIONS) / 2
} else {
    4
};

fn require(response: HostResponse, status: u16) -> Value {
    assert_eq!(response.status, status, "{response:?}");
    response.body
}

async fn ledger(client: &HostClient, session: &str) -> anyhow::Result<Vec<Value>> {
    let response = client.events(session, Some(0)).await?;
    assert_eq!(response.status, 200, "{response:?}");
    Ok(serde_json::from_value(response.body)?)
}

async fn wait_for_event(
    client: &HostClient,
    session: &str,
    timeout_secs: u64,
    predicate: impl Fn(&Value) -> bool,
) -> anyhow::Result<Value> {
    timeout(at_least_the_longest_wait(timeout_secs), async {
        loop {
            let rows = ledger(client, session).await?;
            if let Some(row) = rows.into_iter().find(|row| predicate(row)) {
                return Ok::<_, anyhow::Error>(row);
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await?
}

async fn create_session(client: &HostClient, harness: &str) -> anyhow::Result<String> {
    let opened = require(
        client
            .create_session(json!({"harness":harness,"workspace":"project"}))
            .await?,
        201,
    );
    Ok(opened["id"]
        .as_str()
        .context("missing logical session ID")?
        .to_owned())
}

async fn submit_prompt(client: &HostClient, session: &str, prompt: &str) -> anyhow::Result<String> {
    let submitted = require(client.submit_prompt(session, prompt).await?, 202);
    Ok(submitted["turn_id"]
        .as_str()
        .context("missing turn ID")?
        .to_owned())
}

fn terminal_for(row: &Value, turn: &str) -> bool {
    row["turn_id"] == turn
        && matches!(
            row["kind"].as_str(),
            Some(
                "prompt_finished"
                    | "prompt_cancelled"
                    | "prompt_failed"
                    | "queued_prompt_discarded"
            )
        )
}

fn steered_into(row: &Value, source: &str, active: &str) -> bool {
    row["kind"] == "prompt_submitted"
        && row["source_turn_id"] == source
        && row["turn_id"] == active
        && row["steered"] == true
}

fn assert_contiguous(rows: &[Value]) {
    assert!(!rows.is_empty());
    for (index, row) in rows.iter().enumerate() {
        assert_eq!(row["seq"], json!(index as i64 + 1));
    }
    let unique: BTreeSet<_> = rows.iter().filter_map(|row| row["seq"].as_i64()).collect();
    assert_eq!(unique.len(), rows.len());
}

fn churn_scenario(world: &AcpcWorld, id: &str, version: FakeVersion) -> Scenario {
    let mut scenario = match version {
        FakeVersion::V1 => Scenario::v1(),
        FakeVersion::V2 => Scenario::v2(),
    };
    scenario.agent_name = id.into();
    scenario.session_id = format!("{id}-native");
    scenario.capabilities.system_prompt = true;
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.records_file = Some(world.path(&format!("{id}.jsonl")).display().to_string());
    scenario.record_session_params = true;
    scenario.record_prompts = true;
    scenario.reject_unmatched_responses = true;
    scenario.expect_plain_mcp_boundary = true;
    scenario.validate_prompt_shape = true;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text(format!("{id} answer")), finish()],
    }];
    scenario.repeat_last_prompt = true;
    scenario
}

async fn fd_floor(pid: u32) -> Option<usize> {
    let mut floor = fd_count(pid);
    for _ in 0..8 {
        sleep(Duration::from_millis(40)).await;
        floor = match (floor, fd_count(pid)) {
            (Some(low), Some(current)) => Some(low.min(current)),
            (None, current @ Some(_)) => current,
            (low, None) => low,
        };
    }
    floor
}

#[tokio::test]
async fn host_session_churn_keeps_file_descriptors_flat() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    fs::create_dir(world.workspace.join("project"))?;
    world.seed_fake_harness_as(
        "alpha",
        &churn_scenario(&world, "alpha", FakeVersion::V2),
        true,
    );
    world.seed_fake_harness_as(
        "beta",
        &churn_scenario(&world, "beta", FakeVersion::V1),
        false,
    );
    let (host, client, _) = launch_host(&world, true).await?;
    let mut baseline = None;
    for cycle in 1..=SESSIONS {
        let session = create_session(&client, "alpha").await?;
        let mut feed = client.stream_sse(&session).await?;
        let first = feed
            .next_event(LONGEST_WAIT.as_secs())
            .await?
            .context("SSE replay closed before the first event")?;
        let row: Value = serde_json::from_str(&first.data)?;
        assert_eq!(row["kind"], "session_created");
        drop(feed);
        let turn = submit_prompt(&client, &session, &format!("churn prompt {cycle}")).await?;
        wait_for_event(&client, &session, 10, |row| {
            row["kind"] == "prompt_finished" && row["turn_id"] == turn
        })
        .await?;
        let switched = client
            .post_json(
                &format!("/api/sessions/{session}/switch"),
                json!({"harness":"beta"}),
            )
            .await?;
        assert_eq!(require(switched, 200), json!({"harness":"beta"}));
        let released = client.delete(&format!("/api/sessions/{session}")).await?;
        assert_eq!(released.status, 204, "{released:?}");
        if cycle == WARMUP_SESSIONS {
            baseline = fd_floor(host.pid()).await;
        }
    }
    if let Some(before) = baseline {
        wait_until("as few open files as after the warmup", async || {
            let after = fd_count(host.pid()).unwrap_or_default();
            ensure!(
                after <= before + ALLOWED_GROWTH,
                "host file descriptors grew from {before} after warmup to {after} after churn"
            );
            Ok(())
        })
        .await?;
    }
    let stopped = host.wait_exit(15).await?;
    assert!(stopped.success(), "host did not stop: {}", stopped.stderr);
    world.assert_clean_fixture();
    Ok(())
}

fn storm_scenario(world: &AcpcWorld, release: &std::path::Path) -> Scenario {
    let mut scenario = Scenario::v2().named("storm").session("storm-native");
    scenario.capabilities.mid_turn_steer = true;
    scenario.steer.accept = true;
    scenario.cancel.validate_notification = true;
    scenario.cancel.validate_session_params = true;
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.records_file = Some(world.path("storm.jsonl").display().to_string());
    scenario.record_prompts = true;
    scenario.reject_unmatched_responses = true;
    scenario.expect_plain_mcp_boundary = true;
    scenario.validate_prompt_shape = true;
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("storm active"),
            Step::WaitFile {
                path: release.display().to_string(),
                timeout_ms: Some(8_000),
            },
            finish(),
        ],
    }];
    scenario.repeat_last_prompt = true;
    scenario
}

async fn collect<T>(tasks: Vec<JoinHandle<anyhow::Result<T>>>) -> anyhow::Result<Vec<T>> {
    let mut results = Vec::with_capacity(tasks.len());
    for task in tasks {
        results.push(task.await??);
    }
    Ok(results)
}

async fn wait_for_storm_settlement(
    client: &HostClient,
    session: &str,
    active: &str,
    extra: &[String],
) -> anyhow::Result<Vec<Value>> {
    timeout(LONGEST_WAIT, async {
        loop {
            let rows = ledger(client, session).await?;
            let active_done = rows.iter().any(|row| terminal_for(row, active));
            let extra_done = extra.iter().all(|turn| {
                rows.iter()
                    .any(|row| terminal_for(row, turn) || steered_into(row, turn, active))
            });
            if active_done && extra_done {
                return Ok::<_, anyhow::Error>(rows);
            }
            sleep(Duration::from_millis(25)).await;
        }
    })
    .await?
}

fn assert_extra_turns_settled_once(rows: &[Value], active: &str, extra: &[String]) {
    for turn in extra {
        let steered = rows.iter().any(|row| steered_into(row, turn, active));
        let terminal = rows.iter().any(|row| terminal_for(row, turn));
        assert_ne!(
            steered, terminal,
            "queued prompt was not settled exactly once: {turn}"
        );
    }
}

fn assert_single_terminal_per_turn(rows: &[Value]) {
    let mut counts = BTreeMap::<String, usize>::new();
    for row in rows.iter().filter(|row| {
        matches!(
            row["kind"].as_str(),
            Some(
                "prompt_finished"
                    | "prompt_cancelled"
                    | "prompt_failed"
                    | "queued_prompt_discarded"
            )
        )
    }) {
        if let Some(turn) = row["turn_id"].as_str() {
            *counts.entry(turn.to_owned()).or_default() += 1;
        }
    }
    assert!(
        counts.values().all(|count| *count == 1),
        "at least one turn was finalized more than once: {rows:?}"
    );
}

#[tokio::test]
async fn host_prompt_switch_cancel_ws_reconnect_storm() -> anyhow::Result<()> {
    timeout(LONGEST_WAIT * 3, verify_storm()).await?
}

fn spawn_extra_prompts(
    client: &HostClient,
    session: &str,
) -> Vec<JoinHandle<anyhow::Result<(u16, String)>>> {
    let mut prompt_tasks = Vec::new();
    for index in 0..6 {
        let client = client.clone();
        let session = session.to_owned();
        prompt_tasks.push(tokio::spawn(async move {
            let response = client
                .submit_prompt(&session, &format!("storm extra {index}"))
                .await?;
            let turn = response.body["turn_id"]
                .as_str()
                .context("missing storm turn ID")?
                .to_owned();
            Ok::<_, anyhow::Error>((response.status, turn))
        }));
    }
    prompt_tasks
}

fn spawn_cancellations(
    client: &HostClient,
    session: &str,
    active: &str,
) -> Vec<JoinHandle<anyhow::Result<(u16, bool)>>> {
    let mut cancel_tasks = Vec::new();
    for _ in 0..6 {
        let client = client.clone();
        let session = session.to_owned();
        let active = active.to_owned();
        cancel_tasks.push(tokio::spawn(async move {
            let response = client.cancel_turn(&session, &active).await?;
            let requested = response.body["requested"]
                .as_bool()
                .context("missing cancellation outcome")?;
            Ok::<_, anyhow::Error>((response.status, requested))
        }));
    }
    cancel_tasks
}

fn spawn_stream_reconnects(
    client: &HostClient,
    session: &str,
) -> Vec<JoinHandle<anyhow::Result<usize>>> {
    let mut stream_tasks = Vec::new();
    for _ in 0..4 {
        let client = client.clone();
        let session = session.to_owned();
        stream_tasks.push(tokio::spawn(async move {
            let mut reads = 0;
            for _ in 0..3 {
                let mut stream = client.stream_sse(&session).await?;
                let frame = stream
                    .next_event(LONGEST_WAIT.as_secs())
                    .await?
                    .context("the replay ended before the first event")?;
                let row: Value = serde_json::from_str(&frame.data)?;
                assert_eq!(row["seq"], 1);
                reads += 1;
                drop(stream);
            }
            Ok::<_, anyhow::Error>(reads)
        }));
    }
    stream_tasks
}

fn accepted_distinct_turns(prompts: Vec<(u16, String)>) -> Vec<String> {
    let mut extra_turns = Vec::new();
    for (status, turn) in prompts {
        assert_eq!(status, 202);
        extra_turns.push(turn);
    }
    assert_eq!(extra_turns.len(), 6);
    assert_eq!(
        extra_turns.iter().collect::<BTreeSet<_>>().len(),
        extra_turns.len()
    );
    extra_turns
}

fn assert_first_cancellation_wins(cancels: &[(u16, bool)]) {
    assert_eq!(cancels.len(), 6);
    assert!(
        cancels.iter().all(|(status, _)| *status == 200),
        "cancel statuses: {cancels:?}"
    );
    assert_eq!(
        cancels.iter().filter(|(_, requested)| *requested).count(),
        1,
        "cancellation did not resolve first-responder-wins: {cancels:?}"
    );
}

fn assert_active_turn_cancelled_once(rows: &[Value], active: &str) {
    assert_eq!(
        rows.iter()
            .filter(|row| row["kind"] == "prompt_cancel_requested" && row["turn_id"] == active)
            .count(),
        1,
        "cancel request was not committed exactly once: {rows:?}"
    );
    let active_terminal: Vec<_> = rows
        .iter()
        .filter(|row| terminal_for(row, active))
        .collect();
    assert_eq!(active_terminal.len(), 1, "{rows:?}");
    assert_eq!(active_terminal[0]["kind"], "prompt_cancelled");
}

fn assert_accepted_prompts_were_queued(rows: &[Value], extra: &[String]) {
    for turn in extra {
        assert!(
            rows.iter()
                .any(|row| row["kind"] == "prompt_queued" && row["turn_id"] == turn.as_str()),
            "accepted prompt was not queued in history: {turn}"
        );
    }
}

fn assert_switched_once(rows: &[Value]) {
    let bound = rows
        .iter()
        .filter(|row| row["kind"] == "harness_bound" && row["harness_id"] == "storm-target");
    assert_eq!(bound.count(), 1, "{rows:?}");
}

async fn verify_storm() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    fs::create_dir(world.workspace.join("project"))?;
    let release = world.path("release-storm");
    world.seed_fake_harness("storm", &storm_scenario(&world, &release));
    let mut target = storm_scenario(&world, &release);
    target.agent_name = "storm-target".into();
    target.session_id = "storm-target-native".into();
    target.records_file = Some(world.path("storm-target.jsonl").display().to_string());
    world.seed_fake_harness_as("storm-target", &target, false);
    let (host, client, _) = launch_host(&world, true).await?;
    let session = create_session(&client, "storm").await?;
    let active = submit_prompt(&client, &session, "storm seed").await?;
    wait_for_event(&client, &session, 10, |row| {
        row["kind"] == "agent_update" && row["update"]["content"]["text"] == "storm active"
    })
    .await?;

    let prompt_tasks = spawn_extra_prompts(&client, &session);
    let cancel_tasks = spawn_cancellations(&client, &session, &active);
    let stream_tasks = spawn_stream_reconnects(&client, &session);

    let switch_session = session.clone();
    let switch_client = client.clone();
    let (prompts, cancels, switch_status, stream_reads) = tokio::try_join!(
        collect(prompt_tasks),
        collect(cancel_tasks),
        async move {
            let response = switch_client
                .post_json(
                    &format!("/api/sessions/{switch_session}/switch"),
                    json!({"harness":"storm-target"}),
                )
                .await?;
            Ok::<_, anyhow::Error>(response.status)
        },
        collect(stream_tasks),
    )?;

    assert_eq!(switch_status, 200);
    assert_eq!(stream_reads.iter().sum::<usize>(), 12);
    let extra_turns = accepted_distinct_turns(prompts);
    assert_first_cancellation_wins(&cancels);

    fs::write(&release, b"release")?;
    let rows = wait_for_storm_settlement(&client, &session, &active, &extra_turns).await?;
    assert_contiguous(&rows);
    assert_single_terminal_per_turn(&rows);
    assert_extra_turns_settled_once(&rows, &active, &extra_turns);
    assert_active_turn_cancelled_once(&rows, &active);
    assert!(
        !rows.iter().any(|row| row["kind"] == "prompt_failed"),
        "storm failed at least one turn: {rows:?}"
    );
    assert_accepted_prompts_were_queued(&rows, &extra_turns);
    assert_switched_once(&rows);

    let released = client.delete(&format!("/api/sessions/{session}")).await?;
    assert_eq!(released.status, 204, "{released:?}");
    let fresh = create_session(&client, "storm").await?;
    let fresh_turn = submit_prompt(&client, &fresh, "fresh after storm").await?;
    wait_for_event(&client, &fresh, 10, |row| {
        row["kind"] == "prompt_finished" && row["turn_id"] == fresh_turn
    })
    .await?;
    let released = client.delete(&format!("/api/sessions/{fresh}")).await?;
    assert_eq!(released.status, 204, "{released:?}");
    let stopped = host.wait_exit(15).await?;
    assert!(stopped.success(), "host did not stop: {}", stopped.stderr);
    assert!(
        !stopped.stderr.contains("panicked"),
        "host emitted a panic: {}",
        stopped.stderr
    );
    world.assert_clean_fixture();
    Ok(())
}
