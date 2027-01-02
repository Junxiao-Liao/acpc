use acpc_core::TierCandidate;
use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    AttachScript, FakeVersion, McpCallStep, PromptScript, RpcErrorSpec, Scenario, Step, finish,
    text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, read_jsonl, role_paths, wait_until_agent_is,
};
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, candidate, delegate, join_and_finish, row, run_lead, save_candidates, script, started,
    started_assignments,
};

const TASK: &str = "inspect the parser";
const PROGRESS: &str = "the lexer is fine";

fn limit(retry_after_ms: u64) -> Step {
    Step::Refuse(RpcErrorSpec {
        code: -32603,
        message: "Free usage limit reached. Please try again later.".into(),
        data: Some(json!({"error": {"status": 429, "retryAfterMs": retry_after_ms}})),
    })
}

fn quiet_attach() -> AttachScript {
    AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    }
}

struct Run {
    world: AcpcWorld,
    outcomes: Vec<Value>,
    events: Vec<Value>,
    shown: String,
}

impl Run {
    fn prompts_of(&self, role: &str) -> Vec<String> {
        read_jsonl(&role_paths(&self.world, role).1)
            .iter()
            .filter(|row| row["kind"] == "prompt")
            .filter_map(|row| row["text"].as_str().map(str::to_owned))
            .collect()
    }

    fn told(&self, role: &str) -> String {
        json!(read_jsonl(&role_paths(&self.world, role).1)).to_string()
    }

    fn worker_updates(&self) -> impl Iterator<Item = &Value> {
        self.events
            .iter()
            .map(|event| &event["update"])
            .filter(|update| update["sessionUpdate"] == "subagent_update")
    }
}

async fn run(
    seats: &[&str],
    after_delegation: impl Fn(&AcpcWorld) -> Vec<Step>,
    configure: impl Fn(&str, &mut Scenario),
) -> anyhow::Result<Run> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    let mut first = vec![delegate(
        json!({"tasks":[{"label": "helper", "task": TASK, "candidate": seats[0]}]}),
        "first",
    )];
    if seats.len() == 1 {
        first = vec![delegate(
            json!({"tasks":[{"label": "helper", "task": TASK}]}),
            "first",
        )];
    }
    first.extend(after_delegation(&world));
    first.push(finish());
    lead.prompts = vec![script(first), join_and_finish()];
    world.seed_fake_harness_as("lead", &lead, true);
    let mut logs = vec![lead_log];
    let mut workers: Vec<TierCandidate> = Vec::new();
    for (seat, intelligence) in seats.iter().zip([5, 6, 7]) {
        let (mut worker, log, _) = orchestration_scenario(&world, seat, FakeVersion::V1, false);
        worker.capabilities.load = true;
        worker.attach = Some(quiet_attach());
        worker.prompts = vec![script(vec![text("answered"), finish()])];
        configure(seat, &mut worker);
        world.seed_fake_harness_as(seat, &worker, false);
        logs.push(log);
        workers.push(candidate(seat, None, intelligence));
    }
    save_candidates(&world, Vec::new(), workers).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL, "{}", completed.stderr);
    assert_logs_clean(&logs);
    let session = completed.session_id().expect("session id");
    let rows = read_jsonl(&lead_records);
    let wakeups = rows.iter().filter(|row| row["kind"] == "prompt").count();
    assert_eq!(wakeups, 2, "the lead is woken once: {rows:#?}");
    let outcomes = row(&rows, "join")["outcomes"].clone();
    Ok(Run {
        outcomes: outcomes.as_array().expect("outcomes").clone(),
        events: world.replay_events(&session, None).await,
        shown: completed.stderr,
        world,
    })
}

async fn logged(world: &AcpcWorld, event: &str) -> Value {
    acpc_e2e::db_fixtures::logged_errors(&world.data_dir)
        .await
        .expect("read the log database")
        .into_iter()
        .find(|entry| entry["event"] == event)
        .unwrap_or_else(|| panic!("no {event} in the log"))
}

fn working_then(steps: Vec<Step>) -> PromptScript {
    let mut all = vec![
        Step::Update {
            update: json!({
                "sessionUpdate": "tool_call",
                "toolCallId": "read",
                "title": "Read lexer.rs",
                "status": "completed",
            }),
        },
        text(PROGRESS),
    ];
    all.extend(steps);
    script(all)
}

#[tokio::test]
async fn work_moves_to_another_candidate_when_a_long_limit_begins() -> anyhow::Result<()> {
    let run = Box::pin(run(
        &["first", "second"],
        |_| Vec::new(),
        |seat, worker| {
            if seat == "first" {
                worker.prompts = vec![working_then(vec![limit(4_425_000)])];
            }
        },
    ))
    .await?;
    assert_eq!(run.outcomes.len(), 1, "{:?}", run.outcomes);
    let outcome = &run.outcomes[0];
    assert_eq!(outcome["handle"], "helper", "{outcome}");
    assert_eq!(outcome["status"], "done", "{outcome}");
    assert_eq!(
        outcome["candidate"], "second, moved from first: limit_reached",
        "{outcome}"
    );
    let told = run.told("second");
    for part in [TASK, PROGRESS, "Read lexer.rs", "limit_reached"] {
        assert!(told.contains(part), "{part:?} is missing in {told}");
    }
    assert_eq!(
        started_assignments(&run.world).await?,
        [started("helper", "second", None, 2)]
    );
    let harnesses: Vec<_> = run
        .worker_updates()
        .filter_map(|update| update["harness_id"].as_str())
        .collect();
    assert_eq!(harnesses, ["first", "second", "second"]);
    let ended = run
        .worker_updates()
        .filter(|update| update["state"]["state"] == "idle")
        .count();
    assert_eq!(ended, 1, "the worker ends once");
    let entry = logged(&run.world, "worker_moved").await;
    assert_eq!(entry["details"]["harness_id"], "first", "{entry}");
    let details = &entry["details"];
    assert_eq!(details["kind"], "limit_reached", "{entry}");
    assert_eq!(details["affects"], "model", "{entry}");
    assert_eq!(details["moved_to"], "second", "{entry}");
    assert!(details["retry_at_ms"].is_u64(), "{entry}");
    assert!(details["reason"].is_null(), "{entry}");
    let moved = "Moved to second: first reached a limit";
    assert!(run.shown.contains(moved), "{}", run.shown);
    Ok(())
}

#[tokio::test]
async fn the_last_characters_before_a_failure_reach_the_next_candidate() -> anyhow::Result<()> {
    let last_words = "the lexer is fine, now src/";
    let run = Box::pin(run(
        &["first", "second"],
        |_| Vec::new(),
        |seat, worker| {
            if seat == "first" {
                worker.prompts = vec![script(vec![text(last_words), limit(4_425_000)])];
            }
        },
    ))
    .await?;
    let told = run.told("second");
    assert!(told.contains(last_words), "{told}");
    assert!(run.shown.contains(last_words), "{}", run.shown);
    Ok(())
}

#[tokio::test]
async fn a_task_that_no_work_was_done_for_moves_with_its_own_words() -> anyhow::Result<()> {
    for refusal in ["prompt", "session"] {
        let run = Box::pin(run(
            &["first", "second"],
            |_| Vec::new(),
            |seat, worker| {
                if seat == "first" && refusal == "prompt" {
                    worker.prompts = vec![script(vec![limit(4_425_000)])];
                } else if seat == "first" {
                    worker.session_new_error = Some(RpcErrorSpec {
                        code: -32603,
                        message: "Internal error".into(),
                        data: None,
                    });
                }
            },
        ))
        .await?;
        assert_eq!(run.outcomes[0]["status"], "done", "{:?}", run.outcomes);
        assert_eq!(
            run.prompts_of("second"),
            [TASK],
            "after a refused {refusal}"
        );
        assert!(
            !run.told("second").contains("Resuming"),
            "{}",
            run.told("second")
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_worker_waits_for_a_limit_that_is_shorter_than_its_work() -> anyhow::Result<()> {
    let run = Box::pin(run(
        &["first", "second"],
        |_| Vec::new(),
        |seat, worker| {
            if seat == "first" {
                worker.prompts = vec![working_then(vec![Step::Delay { ms: 2_500 }, limit(1_500)])];
                worker.prompts_by_task = [(
                    "Resume the interrupted assignment using the recovered context.\n\n\
                 Continue from current workspace state; keep completed work."
                        .to_owned(),
                    vec![script(vec![text("the parser is fine"), finish()])],
                )]
                .into();
            }
        },
    ))
    .await?;
    let outcome = &run.outcomes[0];
    assert_eq!(outcome["status"], "done", "{outcome}");
    assert_eq!(outcome["candidate"], "first", "{outcome}");
    assert!(run.prompts_of("second").is_empty());
    assert!(
        run.told("first").contains("\"session_attach\"")
            || run.told("first").contains("session/load"),
        "the session of the worker goes on: {}",
        run.told("first")
    );
    let waits = run
        .worker_updates()
        .filter(|update| update["state"]["reason"] == "limit_reached")
        .collect::<Vec<_>>();
    assert_eq!(waits.len(), 1, "{waits:?}");
    assert!(waits[0]["state"]["until_ms"].is_u64(), "{waits:?}");
    let line = regex::Regex::new(r"helper.*queued · until (\w+ )?\d\d:\d\d · limit reached")?;
    assert!(line.is_match(&run.shown), "{}", run.shown);
    Ok(())
}

#[tokio::test]
async fn limits_of_all_candidates_end_in_one_report() -> anyhow::Result<()> {
    let run = Box::pin(run(
        &["first", "second"],
        |_| Vec::new(),
        |_, worker| {
            worker.prompts = vec![script(vec![limit(1_200)])];
        },
    ))
    .await?;
    assert_eq!(run.outcomes.len(), 1, "{:?}", run.outcomes);
    let outcome = &run.outcomes[0];
    assert_eq!(outcome["status"], "failed", "{outcome}");
    assert_eq!(outcome["failure_kind"], "limit_reached", "{outcome}");
    assert_eq!(outcome["retry_in"], "1m", "{outcome}");
    let entry = logged(&run.world, "worker_failed").await;
    assert_eq!(entry["details"]["worker"], "helper", "{entry}");
    assert!(entry["session_id"].is_string(), "{entry}");
    assert!(
        ["first", "second"].contains(&entry["details"]["harness_id"].as_str().unwrap_or_default()),
        "{entry}"
    );
    let failure = &entry["details"];
    assert_eq!(failure["kind"], "limit_reached", "{failure}");
    assert!(failure["native_session_id"].is_string(), "{failure}");
    for seat in ["first", "second"] {
        let prompts = run.prompts_of(seat).len();
        assert!(
            (1..=2).contains(&prompts),
            "{seat} was asked {prompts} times"
        );
    }
    Ok(())
}

#[tokio::test]
async fn a_message_sent_while_a_worker_waits_arrives_with_the_next_attempt() -> anyhow::Result<()> {
    let message = "also check the comments";
    let after = |world: &AcpcWorld| {
        vec![
            wait_until_agent_is(world, "helper", "state.reason", "limit_reached"),
            Step::McpCall(McpCallStep {
                tool: "message_subagent".into(),
                arguments: json!({"handle": "helper", "message": message}),
                record_as: Some("sent".into()),
                ..McpCallStep::default()
            }),
        ]
    };
    let run = Box::pin(run(&["first"], after, |_, worker| {
        worker.prompts = vec![script(vec![limit(10_000)])];
    }))
    .await?;
    let prompts = run.prompts_of("first");
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    assert!(!prompts[0].contains(message) && prompts[1].contains(message));
    Ok(())
}

#[tokio::test]
async fn an_agent_that_only_says_it_is_at_its_limit_is_not_asked_without_end() -> anyhow::Result<()>
{
    let run = Box::pin(run(
        &["first"],
        |_| Vec::new(),
        |_, worker| {
            let refused = script(vec![text("You have reached your limit."), limit(300)]);
            worker.prompts = vec![refused; 12];
        },
    ))
    .await?;
    let outcome = &run.outcomes[0];
    assert_eq!(outcome["status"], "failed", "{outcome}");
    assert_eq!(outcome["failure_kind"], "limit_reached", "{outcome}");
    let prompts = run.prompts_of("first");
    assert_eq!(prompts.len(), 2, "{prompts:?}");
    Ok(())
}

#[tokio::test]
async fn a_task_is_cancelled_once_while_it_waits_or_moves() -> anyhow::Result<()> {
    for seats in [&["first"][..], &["first", "second"]] {
        let waits_or_moves = match seats {
            [_] => ("state.reason", "limit_reached"),
            _ => ("harness_id", "second"),
        };
        let after = |world: &AcpcWorld| {
            let (field, value) = waits_or_moves;
            vec![
                wait_until_agent_is(world, "helper", field, value),
                Step::McpCall(McpCallStep {
                    tool: "cancel_subagent".into(),
                    arguments: json!({"handle": "helper"}),
                    record_as: Some("cancelled".into()),
                    ..McpCallStep::default()
                }),
            ]
        };
        let run = Box::pin(run(seats, after, |seat, worker| {
            if seat == "first" {
                worker.prompts = vec![script(vec![limit(4_425_000)])];
            } else {
                worker.open_delay_ms = 10_000;
            }
        }))
        .await?;
        assert_eq!(run.outcomes.len(), 1, "{:?}", run.outcomes);
        assert_eq!(run.outcomes[0]["status"], "cancelled", "{:?}", run.outcomes);
        assert_eq!(run.prompts_of("first").len(), 1);
        assert!(run.prompts_of("second").is_empty());
        let ends: Vec<_> = run
            .worker_updates()
            .filter_map(|update| update["state"]["stopReason"].as_str())
            .collect();
        assert_eq!(ends, ["cancelled"]);
        let last = run.worker_updates().last();
        let last = last.map(|update| &update["state"]["state"]);
        assert_eq!(last, Some(&json!("idle")));
    }
    Ok(())
}
