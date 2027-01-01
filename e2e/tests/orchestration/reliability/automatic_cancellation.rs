use std::path::{Path, PathBuf};

use acpc_e2e::acpc_world::{AcpcWorld, run_capture};
use acpc_e2e::fake_acp_spec::{FakeVersion, Step, finish, text};
use acpc_e2e::host_client::{HostClient, launch_host};
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use anyhow::{Context, ensure};
use serde_json::{Value, json};

use crate::candidates::support::{
    ROOT, candidate, delegate, join_and_finish, row, save_candidates, script,
};
use crate::recovery::assignment_rows;

const NEXT: &str = "what is next";

struct Interruption {
    explicit: bool,
    reason: &'static str,
}

fn seed(world: &AcpcWorld) -> (PathBuf, PathBuf, PathBuf) {
    let working = world.path("worker-active");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"helper","task":"long task"}]}),
                "delegated",
            ),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains { text: NEXT.into() },
            text("ready"),
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    let (mut worker, _, _) = orchestration_scenario(world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![
        text("half of the work"),
        Step::WriteFile {
            path: working.display().to_string(),
            content: "active".into(),
        },
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ])];
    world.seed_fake_harness_as("worker", &worker, false);
    (working, lead_log, lead_records)
}

fn seed_keep_alive(world: &AcpcWorld) -> (PathBuf, PathBuf, PathBuf, PathBuf) {
    let working = world.path("worker-active");
    let release = world.path("worker-release");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"helper","task":"long task"}]}),
                "delegated",
            ),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains { text: NEXT.into() },
            Step::ExpectPromptContains {
                text: "running subagents were kept alive".into(),
            },
            Step::WriteFile {
                path: release.display().to_string(),
                content: "go".into(),
            },
            text("ready"),
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    let (mut worker, _, _) = orchestration_scenario(world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![
        Step::WriteFile {
            path: working.display().to_string(),
            content: "active".into(),
        },
        Step::WaitFile {
            path: release.display().to_string(),
            timeout_ms: Some(15_000),
        },
        text("worker finished after follow-up"),
        finish(),
    ])];
    world.seed_fake_harness_as("worker", &worker, false);
    (working, release, lead_log, lead_records)
}

async fn submit(client: &HostClient, session: &str, prompt: &str) -> anyhow::Result<String> {
    let submitted = client.submit_prompt(session, prompt).await?;
    ensure!(submitted.ok(), "{}", submitted.raw);
    Ok(submitted.body["turn_id"]
        .as_str()
        .context("submitted turn has no ID")?
        .to_owned())
}

async fn lead_hears_of_it(interruption: Interruption) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let (working, lead_log, lead_records) = seed(&world);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let (host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"lead","workspace":"project"}))
        .await?;
    ensure!(created.status == 201, "{}", created.raw);
    let session = created.body["id"]
        .as_str()
        .context("session id")?
        .to_owned();
    let mut stream = client.stream_sse(&session).await?;
    let first = submit(&client, &session, "start").await?;
    wait_for_file(&working, 20).await?;
    if interruption.explicit {
        let reply = client.cancel_turn(&session, &first).await?;
        ensure!(reply.ok(), "{}", reply.raw);
        stream
            .wait_for_json("\"kind\":\"prompt_cancelled\"", 30)
            .await?;
    }
    submit(&client, &session, NEXT).await?;
    stream
        .wait_for_json("\"kind\":\"prompt_finished\"", 30)
        .await?;
    drop(stream);
    ensure!(host.wait_exit(20).await?.success());
    assert_logs_clean(&[lead_log]);
    let assignments = assignment_rows(&world.data_dir).await?;
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0]["status"], "cancelled");
    assert_lead_was_told(&lead_records, interruption.reason)
}

fn assert_lead_was_told(lead_records: &Path, reason: &str) -> anyhow::Result<()> {
    let rows = read_jsonl(lead_records);
    let outcome: &Value = &row(&rows, "join")["outcomes"][0];
    assert_eq!(outcome["status"], "cancelled", "{outcome}");
    assert_eq!(outcome["resumable"], true, "{outcome}");
    let report = outcome["report"].as_str().unwrap_or_default();
    assert!(report.contains(reason), "{report}");
    assert!(report.contains("half of the work"), "{report}");
    let handle = outcome["handle"].as_str().context("handle")?;
    let instruction = outcome["resume_instruction"].as_str().unwrap_or_default();
    assert!(
        instruction.contains("resume_handle") && instruction.contains(handle),
        "{instruction}"
    );
    Ok(())
}

#[tokio::test]
async fn follow_up_message_keeps_worker_alive_and_wakes_the_lead() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    std::fs::create_dir(world.workspace.join("project"))?;
    let (working, _, lead_log, lead_records) = seed_keep_alive(&world);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let (host, client, _) = launch_host(&world, true).await?;
    let created = client
        .create_session(json!({"harness":"lead","workspace":"project"}))
        .await?;
    ensure!(created.status == 201, "{}", created.raw);
    let session = created.body["id"]
        .as_str()
        .context("session id")?
        .to_owned();
    let mut stream = client.stream_sse(&session).await?;
    submit(&client, &session, "start").await?;
    wait_for_file(&working, 20).await?;
    submit(&client, &session, NEXT).await?;
    stream
        .wait_for_json("\"kind\":\"prompt_finished\"", 30)
        .await?;
    drop(stream);
    ensure!(host.wait_exit(20).await?.success());
    assert_logs_clean(&[lead_log]);
    let assignments = assignment_rows(&world.data_dir).await?;
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0]["status"], "completed");
    let events = world.replay_events(&session, None).await;
    assert!(
        !events
            .iter()
            .any(|event| event["kind"] == "prompt_cancelled"),
        "{events:?}"
    );
    assert!(
        events.iter().any(|event| {
            event["kind"] == "prompt_submitted" && event["text"] == NEXT && event["steered"] == true
        }),
        "{events:?}"
    );
    let rows = read_jsonl(&lead_records);
    let outcome = &row(&rows, "join")["outcomes"][0];
    assert_eq!(outcome["status"], "done", "{outcome}");
    assert_eq!(outcome["report"], "worker finished after follow-up");
    Ok(())
}

#[tokio::test]
async fn worker_of_a_cancelled_turn_is_reported_to_the_lead_in_the_next_turn() -> anyhow::Result<()>
{
    Box::pin(lead_hears_of_it(Interruption {
        explicit: true,
        reason: "the user stopped the turn",
    }))
    .await
}

async fn silent_worker_is_ended(steps: Vec<Step>, report: &str) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"helper","task":"long task"}]}),
                "delegated",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    world.seed_fake_harness_as("lead", &lead, true);
    let (mut worker, _, _) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(steps)];
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(&world, Vec::new(), vec![candidate("worker", None, 5)]).await?;
    let mut command = world.command();
    command
        .env("ACPC_WORKER_SILENCE_SECS", "2")
        .current_dir(&world.workspace)
        .args(["--harness", "lead", "--prompt", ROOT]);
    let completed = run_capture(&mut command, 30).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert!(completed.stderr.contains(report), "{}", completed.stderr);
    assert_logs_clean(&[lead_log]);
    let rows = read_jsonl(&lead_records);
    let outcome = &row(&rows, "join")["outcomes"][0];
    assert_eq!(outcome["status"], "failed", "{outcome}");
    assert_eq!(outcome["failure_kind"], "timed_out", "{outcome}");
    assert!(
        outcome["report"]
            .as_str()
            .unwrap_or_default()
            .contains(report),
        "{outcome}"
    );
    Ok(())
}

fn until_cancelled() -> [Step; 2] {
    [
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ]
}

#[tokio::test]
async fn worker_that_only_reports_its_usage_counts_as_silent() -> anyhow::Result<()> {
    let heartbeat = [
        Step::Usage {
            used: 10,
            size: 100,
            cost: None,
        },
        Step::Delay { ms: 500 },
    ];
    let mut steps = [&heartbeat[..]; 8].concat();
    steps.extend(until_cancelled());
    Box::pin(silent_worker_is_ended(
        steps,
        "no sign of life for 2 seconds",
    ))
    .await
}

fn command_update(id: &str, command: &str, status: &str) -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate":"tool_call",
            "toolCallId":id,
            "title":"bash",
            "kind":"execute",
            "rawInput":{"operation":json!({"command":command}).to_string()},
            "status":status
        }),
    }
}

#[tokio::test]
async fn the_report_about_a_silent_worker_names_the_command_that_still_runs() -> anyhow::Result<()>
{
    let running = [
        command_update("first", "make", "in_progress"),
        command_update("first", "make", "completed"),
        command_update("second", "python3 train.py", "in_progress"),
    ];
    let steps = running.into_iter().chain(until_cancelled()).collect();
    Box::pin(silent_worker_is_ended(
        steps,
        "no sign of life for 2 seconds while running `python3 train.py`",
    ))
    .await
}
