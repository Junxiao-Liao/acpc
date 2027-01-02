use acpc_core::TierCandidate;
use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, RpcErrorSpec, Step, finish, text};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, LARGE, OTHER, SMALL, candidate, delegate, join_and_finish, model, offered_workers,
    refused_delegate, row, run_lead, save_candidates, script, started, started_assignments,
};

fn refusing(error: RpcErrorSpec) -> PromptScript {
    script(vec![Step::Refuse(error)])
}

fn answering() -> PromptScript {
    script(vec![text("answered"), finish()])
}

fn rate_limit(retry_after_ms: u64) -> RpcErrorSpec {
    RpcErrorSpec {
        code: -32603,
        message: "Provider returned error 429: Rate limit exceeded: free-models-per-min".into(),
        data: Some(json!({"retryAfterMs": retry_after_ms})),
    }
}

fn usage_limit(retry_after_ms: u64) -> RpcErrorSpec {
    RpcErrorSpec {
        code: -32603,
        message: "Free usage limit reached. Please try again later.".into(),
        data: Some(json!({
            "error": {"name": "AI_APICallError", "status": 429, "retryAfterMs": retry_after_ms}
        })),
    }
}

fn login() -> RpcErrorSpec {
    RpcErrorSpec {
        code: -32000,
        message: "Authentication required".into(),
        data: None,
    }
}

fn after_update(steps: Vec<Step>) -> PromptScript {
    let mut all = vec![Step::ExpectPromptContains {
        text: "ACPC SUBAGENT UPDATE".into(),
    }];
    all.extend(steps);
    all.push(finish());
    script(all)
}

fn first_delegation(chosen: Option<&str>) -> PromptScript {
    script(vec![
        delegate(json!({"tasks":[task("first", chosen)]}), "first"),
        finish(),
    ])
}

fn task(name: &str, chosen: Option<&str>) -> Value {
    let mut arguments = json!({"label": name, "task": format!("{name} task")});
    if let Some(chosen) = chosen {
        arguments["candidate"] = json!(chosen);
    }
    arguments
}

async fn run(
    workers: Vec<TierCandidate>,
    first_answer: PromptScript,
    lead_prompts: Vec<PromptScript>,
) -> anyhow::Result<(AcpcWorld, Vec<Value>)> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = lead_prompts;
    world.seed_fake_harness_as("lead", &lead, true);
    let mut logs = vec![lead_log];
    for role in ["worker", "other"] {
        let (mut worker, log, _) = orchestration_scenario(&world, role, FakeVersion::V1, false);
        if role == "worker" {
            worker.controls.models = ["small", "large"].map(model).to_vec();
            worker.controls.current_model = "small".into();
        }
        worker.prompts = vec![answering()];
        if role == "worker" {
            worker
                .prompts_by_task
                .insert("first task".into(), vec![first_answer.clone()]);
        }
        world.seed_fake_harness_as(role, &worker, false);
        logs.push(log);
    }
    save_candidates(&world, Vec::new(), workers).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&logs);
    Ok((world, read_jsonl(&lead_records)))
}

fn text_of(row: &Value) -> String {
    row.to_string()
}

#[tokio::test]
async fn rate_limited_candidate_is_passed_over_until_its_limit_ends() -> anyhow::Result<()> {
    let (world, rows) = Box::pin(run(
        offered_workers(),
        refusing(rate_limit(20_000)),
        vec![
            first_delegation(Some(SMALL)),
            after_update(vec![
                refused_delegate(json!({"tasks":[task("second", None)]}), "offered"),
                delegate(json!({"tasks":[task("second", Some(SMALL))]}), "second"),
            ]),
            after_update(vec![
                Step::Delay { ms: 20_500 },
                delegate(json!({"tasks":[task("third", Some(SMALL))]}), "third"),
            ]),
            join_and_finish(),
        ],
    ))
    .await?;
    let offered = text_of(row(&rows, "offered"));
    assert!(
        offered.contains("worker/small (intelligence 3), unavailable for about"),
        "{offered}"
    );
    assert!(
        !offered.contains("worker/large (intelligence 9), unavailable"),
        "{offered}"
    );
    let second = text_of(row(&rows, "second"));
    assert!(second.contains("runs its assignment instead"), "{second}");
    assert!(!text_of(row(&rows, "third")).contains("unavailable"));
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("first", "other", None, 2),
            started("second", "other", None, 1),
            started("third", "worker", Some("small"), 1),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn usage_limit_with_a_stated_time_rests_the_candidate_until_then() -> anyhow::Result<()> {
    let (_world, rows) = Box::pin(run(
        offered_workers(),
        refusing(usage_limit(4_425_000)),
        vec![
            first_delegation(Some(SMALL)),
            after_update(vec![
                refused_delegate(json!({"tasks":[task("second", None)]}), "offered"),
                text(FINAL),
            ]),
        ],
    ))
    .await?;
    let offered = text_of(row(&rows, "offered"));
    let seconds: u64 = offered
        .split_once("unavailable for about ")
        .and_then(|(_, rest)| rest.split(' ').next()?.parse().ok())
        .unwrap_or_default();
    assert!((4_300..=4_425).contains(&seconds), "{offered}");
    Ok(())
}

#[tokio::test]
async fn harness_that_needs_a_login_is_passed_over_with_all_its_models() -> anyhow::Result<()> {
    let (world, rows) = Box::pin(run(
        offered_workers(),
        refusing(login()),
        vec![
            first_delegation(Some(SMALL)),
            after_update(vec![delegate(
                json!({"tasks":[task("second", Some(LARGE))]}),
                "second",
            )]),
            join_and_finish(),
        ],
    ))
    .await?;
    assert!(text_of(row(&rows, "second")).contains(OTHER));
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("first", "other", None, 2),
            started("second", "other", None, 1),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn only_candidate_waits_until_its_rate_limit_ends() -> anyhow::Result<()> {
    let (world, rows) = Box::pin(run(
        vec![candidate("worker", None, 5)],
        refusing(rate_limit(5_000)),
        vec![
            first_delegation(None),
            after_update(vec![delegate(
                json!({"tasks":[task("second", None)]}),
                "second",
            )]),
            join_and_finish(),
        ],
    ))
    .await?;
    let second = text_of(row(&rows, "second"));
    assert!(
        second.contains("waits and starts by itself afterwards"),
        "{second}"
    );
    let outcomes = &row(&rows, "join")["outcomes"];
    assert_eq!(outcomes[0]["status"], "done", "{outcomes}");
    assert_eq!(started_assignments(&world).await?.len(), 2);
    Ok(())
}

#[tokio::test]
async fn trouble_that_a_worker_got_over_does_not_explain_a_later_failure() -> anyhow::Result<()> {
    let (world, _) = Box::pin(run(
        offered_workers(),
        script(vec![
            Step::Notice {
                severity: "warning".into(),
                title: "Usage limit reached for the first key".into(),
                description: None,
            },
            text("went on with the second key"),
            Step::Finish {
                stop_reason: Some("error".into()),
            },
        ]),
        vec![
            first_delegation(Some(SMALL)),
            after_update(vec![delegate(
                json!({"tasks":[task("second", Some(SMALL))]}),
                "second",
            )]),
            join_and_finish(),
        ],
    ))
    .await?;
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("first", "worker", Some("small"), 1),
            started("second", "worker", Some("small"), 1),
        ]
    );
    Ok(())
}
