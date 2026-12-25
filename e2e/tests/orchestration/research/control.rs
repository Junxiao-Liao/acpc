use std::path::{Path, PathBuf};
use std::time::Duration;

use acpc_core::ConcurrencyLimit;
use acpc_e2e::acpc_world::harness_is_closed;
use acpc_e2e::fake_acp_spec::AttachScript;
use acpc_e2e::interactive::wait_for_file;
use acpc_e2e::process::{CliOutcome, CliSession};
use tokio::io::AsyncWriteExt;
use tokio::net::TcpListener;

use crate::candidates::support::{limit, save_limits};
use crate::recovery::assignment_rows;
use crate::stress::sigkill_orphans_scavenged_while_live_artifacts_survive::artifact_entries;
use crate::stress::support::{tmp_leftovers, wait_no_environ_pids, wp};
use acpc_e2e::orchestration_support::research::*;

const NEXT_PROMPT: &str = "what comes next";

#[derive(Clone, Copy, PartialEq)]
enum Moment {
    LeadOpens,
    LeadWorks,
    WorkerOpens,
    WorkerWorks,
    WorkerIsQueued,
    ReportIsPublished,
    CitationsAreChecked,
    CitationsAreRepaired,
}

const MOMENTS: [Moment; 8] = [
    Moment::LeadOpens,
    Moment::LeadWorks,
    Moment::WorkerOpens,
    Moment::WorkerWorks,
    Moment::WorkerIsQueued,
    Moment::ReportIsPublished,
    Moment::CitationsAreChecked,
    Moment::CitationsAreRepaired,
];

impl Moment {
    fn comes_after_the_report(self) -> bool {
        matches!(
            self,
            Self::ReportIsPublished | Self::CitationsAreChecked | Self::CitationsAreRepaired
        )
    }

    fn sessions_opened_before(self) -> Option<usize> {
        match self {
            Self::LeadOpens => Some(1),
            Self::WorkerOpens => Some(2),
            Self::LeadWorks
            | Self::WorkerWorks
            | Self::WorkerIsQueued
            | Self::ReportIsPublished
            | Self::CitationsAreChecked
            | Self::CitationsAreRepaired => None,
        }
    }
}

struct Running {
    world: AcpcWorld,
    tmp_dir: PathBuf,
    session: CliSession,
    held_open: Option<tokio::net::TcpStream>,
}

fn stay_here(world: &AcpcWorld) -> Vec<Step> {
    vec![
        Step::WriteFile {
            path: wp(world, "reached"),
            content: "reached".into(),
        },
        Step::WaitCancel,
        Step::Finish {
            stop_reason: Some("cancelled".into()),
        },
    ]
}

fn scenario(world: &AcpcWorld, moment: Moment) -> Scenario {
    let (mut agent, _, _) =
        orchestration_capability_scenario(world, "lead", FakeVersion::V1, true, false, true);
    let until = |here: &[Moment], mut before: Vec<Step>, after: Vec<Step>| {
        before.extend(if here.contains(&moment) {
            stay_here(world)
        } else {
            after
        });
        vec![script(before)]
    };
    let tasks = match moment {
        Moment::WorkerIsQueued => vec![json!({"task":WORKER_QUESTION}); 2],
        _ => vec![json!({"task":WORKER_QUESTION})],
    };
    let mut lead = until(
        &[Moment::LeadWorks],
        vec![page_opened("open", PAGE, FACT), save(PAGE, FACT)],
        vec![
            call("delegate", json!({"tasks":tasks}), "delegate"),
            finish(),
        ],
    );
    lead.extend(until(
        &[Moment::ReportIsPublished],
        vec![publish("It is 330 metres tall [p1].")],
        vec![finish()],
    ));
    lead.push(script(stay_here(world)));
    research_lead(&mut agent, lead);
    let worker = until(
        &[Moment::WorkerWorks, Moment::WorkerIsQueued],
        vec![page_opened("open-2", PAGE, FACT)],
        vec![text("330 metres."), finish()],
    );
    researcher(&mut agent, WORKER_QUESTION, worker);
    agent.prompts = until(
        &[Moment::CitationsAreChecked],
        Vec::new(),
        vec![text("1 no"), finish()],
    );
    agent
}

async fn start(
    agent: Scenario,
    world: AcpcWorld,
    limits: Vec<ConcurrencyLimit>,
) -> anyhow::Result<(AcpcWorld, PathBuf, CliSession)> {
    world.seed_fake_harness_as("lead", &agent, true);
    Box::pin(save_limits(&world, limits)).await?;
    let tmp_dir = world.path("tmpartifacts");
    std::fs::create_dir(&tmp_dir)?;
    let mut command = research_command(&world, COMMAND, &["--allow-web"]);
    command.env("TMPDIR", &tmp_dir);
    let session = CliSession::spawn_command(command)?;
    Ok((world, tmp_dir, session))
}

async fn run_until(moment: Moment) -> anyhow::Result<Running> {
    let world = AcpcWorld::new();
    let mut agent = scenario(&world, moment);
    let Some(sessions) = moment.sessions_opened_before() else {
        let limits = match moment {
            Moment::WorkerIsQueued => vec![limit("lead", None, 1)],
            _ => Vec::new(),
        };
        let (world, tmp_dir, session) = start(agent, world, limits).await?;
        wait_for_file(&world.path("reached"), 20).await?;
        return Ok(Running {
            world,
            tmp_dir,
            session,
            held_open: None,
        });
    };
    let listener = TcpListener::bind(("127.0.0.1", 0)).await?;
    agent.session_new_gate = Some(listener.local_addr()?);
    let (world, tmp_dir, session) = start(agent, world, Vec::new()).await?;
    let held_open = tokio::time::timeout(Duration::from_secs(20), async {
        for _ in 0..sessions {
            listener.accept().await?.0.write_u8(1).await?;
        }
        listener.accept().await.map(|(stream, _)| stream)
    })
    .await??;
    Ok(Running {
        world,
        tmp_dir,
        session,
        held_open: Some(held_open),
    })
}

async fn assert_no_process_left(world: &AcpcWorld) {
    let left = wait_no_environ_pids(&wp(world, "lead.jsonl"), 10).await;
    assert!(left.is_empty(), "processes survived: {left:?}");
}

async fn assert_ledger_is_closed(data_dir: &Path) -> anyhow::Result<()> {
    for row in assignment_rows(data_dir).await? {
        assert_eq!(row["outcome_consumed"], 1, "{row}");
        assert!(row["ended_at_ms"].is_number(), "{row}");
        assert_ne!(row["status"], "running", "{row}");
    }
    Ok(())
}

fn as_completed(outcome: CliOutcome) -> Completed {
    Completed {
        code: outcome.status.code(),
        stdout: outcome.stdout,
        stderr: outcome.stderr,
    }
}

#[tokio::test]
async fn stopping_at_any_moment_leaves_only_a_published_report() -> anyhow::Result<()> {
    for moment in MOMENTS {
        let running = run_until(moment).await?;
        running.session.interrupt();
        running
            .session
            .wait_stderr("Stopping the research.", 1, 10)
            .await?;
        if let Some(mut gate) = running.held_open {
            gate.write_u8(1).await?;
        }
        let completed = as_completed(running.session.wait_exit(20).await?);
        assert_eq!(completed.code, Some(1), "{}", completed.stderr);
        let published = moment.comes_after_the_report();
        assert_eq!(completed.stdout.is_empty(), !published);
        assert_eq!(
            completed.stdout.contains("It is 330 metres tall [1"),
            published,
            "{}",
            completed.stdout
        );
        assert!(
            completed.stderr.contains("Error: Research stopped"),
            "{}",
            completed.stderr
        );
        assert_no_process_left(&running.world).await;
        let leftovers = tmp_leftovers(&running.tmp_dir);
        assert!(leftovers.is_empty(), "{leftovers:?}");
        assert_ledger_is_closed(&running.world.data_dir).await?;
        let events = events(&running.world, &completed).await;
        assert_eq!(parts(&events, "end")[0]["reason"], "stopped");
        assert_eq!(parts(&events, "report").len(), usize::from(published));
        assert_eq!(
            events.last().expect("events")["kind"],
            "prompt_cancelled",
            "{events:?}"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_second_interrupt_quits_at_once() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut steps = stay_here(&world);
    steps.truncate(1);
    steps.extend([Step::Delay { ms: 60_000 }, finish()]);
    research_lead(&mut agent, vec![script(steps)]);
    let (world, _, session) = start(agent, world, Vec::new()).await?;
    wait_for_file(&world.path("reached"), 20).await?;
    session.interrupt();
    session
        .wait_stderr("Press Ctrl+C again to quit at once.", 1, 10)
        .await?;
    session.interrupt();
    let outcome = session.wait_exit(5).await?;
    assert_eq!(outcome.status.code(), Some(130), "{}", outcome.stderr);
    assert_no_process_left(&world).await;
    Ok(())
}

#[tokio::test]
async fn a_killed_run_is_closed_when_its_session_is_opened_again() -> anyhow::Result<()> {
    for moment in MOMENTS {
        let running = run_until(moment).await?;
        let pid = running.session.pid();
        let session_id = running.session.wait_session_id(5).await?.to_string();
        nix::sys::signal::kill(
            nix::unistd::Pid::from_raw(i32::try_from(pid)?),
            nix::sys::signal::Signal::SIGKILL,
        )?;
        running.session.wait_exit(10).await?;
        drop(running.held_open);
        assert_no_process_left(&running.world).await;

        let world = running.world;
        let mut agent = harness(&world, "lead");
        agent.log_file = Some(wp(&world, "resumed.log"));
        agent.capabilities.load = true;
        agent.attach = Some(AttachScript {
            steps: vec![finish()],
            ..AttachScript::default()
        });
        agent.prompts = vec![script(vec![text("nothing is waiting"), finish()])];
        world.seed_fake_harness_as("lead", &agent, true);
        let mut command = world.command();
        command
            .args(["--resume", &session_id, "--prompt", NEXT_PROMPT])
            .current_dir(&world.workspace)
            .env("TMPDIR", &running.tmp_dir)
            .env("ACPC_SCAVENGE_GRACE_MS", "0");
        let completed = Box::pin(run_capture(&mut command, 20)).await;

        assert!(completed.success(), "{}", completed.stderr);
        assert_eq!(completed.stdout, "nothing is waiting");
        assert_logs_clean(&[world.path("resumed.log")]);
        let sockets_and_shims = artifact_entries(&running.tmp_dir, "acpc-");
        assert!(sockets_and_shims.is_empty(), "{sockets_and_shims:?}");
        assert_ledger_is_closed(&world.data_dir).await?;
        let events = world.replay_events(&session_id, None).await;
        assert!(
            events
                .iter()
                .any(|event| event["reason"] == "interrupted_by_crash"),
            "{events:?}"
        );
        let told = serde_json::to_string(&events)?;
        assert!(!told.contains("resume_handle"), "{told}");
        let asked: Vec<_> = records(&world, "lead")
            .into_iter()
            .filter(|row| row["kind"] == "prompt")
            .filter_map(|row| row["text"].as_str().map(str::to_owned))
            .filter(|text| text.contains(NEXT_PROMPT))
            .collect();
        assert_eq!(asked.len(), 1, "{asked:?}");
        assert!(!asked[0].contains("SUBAGENT UPDATE"), "{asked:?}");
    }
    Ok(())
}

#[tokio::test]
async fn a_crashed_worker_is_reported_to_the_lead_and_the_run_goes_on() {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    research_lead(
        &mut agent,
        vec![
            script(vec![
                page_opened("open", PAGE, FACT),
                save(PAGE, FACT),
                delegate(WORKER_QUESTION),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "\"status\":\"failed\"".into(),
                },
                publish("It is 330 metres tall [p1]."),
                finish(),
            ]),
        ],
    );
    researcher(
        &mut agent,
        WORKER_QUESTION,
        vec![script(vec![Step::Exit { code: 9 }])],
    );
    world.seed_fake_harness_as("lead", &agent, true);

    let completed = research(&world, &["--allow-web"]).await;

    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[role_paths(&world, "lead").0]);
}

async fn lead_crashes_after(steps: Vec<Step>) -> anyhow::Result<(Completed, Vec<Value>)> {
    let world = AcpcWorld::new();
    let mut agent = harness(&world, "lead");
    let mut first = vec![
        page_opened("open", PAGE, FACT),
        save(PAGE, FACT),
        delegate(WORKER_QUESTION),
        Step::WaitFile {
            path: wp(&world, "reached"),
            timeout_ms: Some(10_000),
        },
    ];
    first.extend(steps);
    first.push(Step::Exit { code: 9 });
    research_lead(&mut agent, vec![script(first)]);
    let worker = script(stay_here(&world));
    researcher(&mut agent, WORKER_QUESTION, vec![worker]);
    world.seed_fake_harness_as("lead", &agent, true);
    let completed = research(&world, &["--allow-web"]).await;
    assert_no_process_left(&world).await;
    assert!(harness_is_closed(&role_paths(&world, "lead").2));
    assert_ledger_is_closed(&world.data_dir).await?;
    let events = events(&world, &completed).await;
    Ok((completed, events))
}

#[tokio::test]
async fn a_crashed_lead_ends_the_run_and_its_workers() -> anyhow::Result<()> {
    let (completed, events) = lead_crashes_after(Vec::new()).await?;
    assert_eq!(completed.code, Some(1));
    assert!(completed.stdout.is_empty(), "{}", completed.stdout);
    let end = parts(&events, "end")[0];
    assert_eq!(end["reason"], "failed");
    let reason = end["message"].as_str().expect("reason");
    assert!(
        completed.stderr.contains(&format!("Error: {reason}")),
        "{}",
        completed.stderr
    );
    assert_eq!(events.last().expect("events")["kind"], "prompt_failed");
    Ok(())
}

#[tokio::test]
async fn a_published_report_survives_a_crash_of_the_lead() -> anyhow::Result<()> {
    let (completed, events) =
        lead_crashes_after(vec![publish("It is 330 metres tall [p1].")]).await?;
    assert!(completed.success(), "{}", completed.stderr);
    assert!(completed.stdout.contains("It is 330 metres tall [1]."));
    assert_eq!(parts(&events, "end")[0]["reason"], "completed");
    Ok(())
}
