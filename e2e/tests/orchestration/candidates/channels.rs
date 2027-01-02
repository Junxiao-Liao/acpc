use std::path::Path;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, Step, WorkerCommandStep, finish, text};
use acpc_e2e::orchestration_support::surface::surface_request;
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, read_jsonl, wait_until_workers_answered,
};
use serde_json::{Value, json};

use super::support::{
    FINAL, LARGE, OFFERED_LIST, OTHER, SMALL, delegate, join_and_finish, model, offered_workers,
    refused_delegate, row, run_lead, save_candidates, script, seed_answering_workers, started,
    started_assignments,
};

struct Channel {
    mcp_http: bool,
    mcp_stdio: bool,
    argument: &'static str,
}

fn batch() -> Value {
    json!([
        {"label":"beta","task":"beta task","candidate":LARGE},
        {"label":"gamma","task":"gamma task","candidate":OTHER},
    ])
}

fn release_and_wait(gate: &Path) -> Vec<Step> {
    let mut steps = vec![Step::WriteFile {
        path: gate.display().to_string(),
        content: "release".into(),
    }];
    steps.extend(wait_until_workers_answered(
        gate,
        &["alpha task", "beta task", "gamma task"],
    ));
    steps
}

fn assert_schema_offers_the_candidates(tools: &Value) {
    let schema = &tools["response"]["result"]["tools"][0]["inputSchema"];
    let names = json!([SMALL, OTHER, LARGE]);
    assert!(schema["properties"].get("candidate").is_none());
    assert!(schema.get("not").is_none());
    assert_eq!(
        schema["properties"]["tasks"]["items"]["properties"]["candidate"]["enum"],
        names
    );
    let validator = jsonschema::draft202012::new(schema).expect("delegate schema");
    for accepted in [
        json!({"tasks":[{"task":"look","candidate":SMALL}]}),
        json!({"tasks":[{"resume_handle":"abc"}]}),
        json!({"tasks":batch()}),
    ] {
        assert!(validator.is_valid(&accepted), "{accepted}");
    }
    for refused in [
        json!({"task":"look","candidate":SMALL}),
        json!({"tasks":[{"task":"look"}]}),
        json!({"tasks":[{"task":"look","candidate":"worker"}]}),
        json!({"tasks":batch(),"candidate":SMALL}),
    ] {
        assert!(!validator.is_valid(&refused), "{refused}");
    }
}

async fn candidates_run_what_they_were_given(
    channel: Channel,
    prompts: impl FnOnce(&Path) -> Vec<PromptScript>,
) -> anyhow::Result<Vec<Value>> {
    let world = AcpcWorld::new();
    let gate = world.workspace.join("worker-gate");
    let (mut lead, lead_log, lead_records) = orchestration_capability_scenario(
        &world,
        "lead",
        FakeVersion::V1,
        true,
        channel.mcp_http,
        channel.mcp_stdio,
    );
    if !channel.mcp_http && !channel.mcp_stdio {
        lead.expect_delegation_env = None;
    }
    lead.prompts = prompts(&gate);
    lead.prompts.push(join_and_finish());
    world.seed_fake_harness_as("lead", &lead, true);
    let worker_logs = seed_answering_workers(&world, &gate);
    save_candidates(&world, Vec::new(), offered_workers()).await?;
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, FINAL);
    assert_logs_clean(&[lead_log]);
    assert_logs_clean(&worker_logs);
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("alpha", "worker", Some("small"), 1),
            started("beta", "worker", Some("large"), 1),
            started("gamma", "other", None, 1),
        ]
    );
    let rows = read_jsonl(&lead_records);
    let told = row(&rows, "session_new")["system_text"]
        .as_str()
        .unwrap_or_default();
    assert!(told.contains(OFFERED_LIST), "{told}");
    assert!(told.contains(channel.argument), "{told}");
    let mut finished: Vec<(&str, &str)> = row(&rows, "join")["outcomes"]
        .as_array()
        .expect("outcomes")
        .iter()
        .map(|outcome| {
            (
                outcome["label"].as_str().unwrap_or_default(),
                outcome["candidate"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    finished.sort_unstable();
    assert_eq!(
        finished,
        [("alpha", SMALL), ("beta", LARGE), ("gamma", OTHER)]
    );
    Ok(rows)
}

async fn over_mcp(mcp_stdio: bool) -> anyhow::Result<()> {
    let channel = Channel {
        mcp_http: !mcp_stdio,
        mcp_stdio,
        argument: "in the `candidate` argument of `delegate`:",
    };
    let rows = Box::pin(candidates_run_what_they_were_given(channel, |gate| {
        let mut steps = vec![
            surface_request("tools/list", "tools"),
            refused_delegate(
                json!({"tasks":[{"label":"alpha","task":"alpha task"}]}),
                "refused",
            ),
            delegate(
                json!({"tasks":[{"label":"alpha","task":"alpha task","candidate":SMALL}]}),
                "alpha",
            ),
            delegate(json!({"tasks":batch()}), "batch"),
        ];
        steps.extend(release_and_wait(gate));
        steps.push(finish());
        vec![script(steps)]
    }))
    .await?;
    assert_schema_offers_the_candidates(row(&rows, "tools"));
    let refused = row(&rows, "refused")["text"].as_str().unwrap_or_default();
    assert!(refused.contains("Nothing was started"), "{refused}");
    assert!(refused.contains(OFFERED_LIST), "{refused}");
    let alpha: Value = serde_json::from_str(row(&rows, "alpha")["text"].as_str().unwrap_or(""))?;
    assert_eq!(alpha["delegated"][0]["candidate"], SMALL);
    Ok(())
}

#[tokio::test]
async fn http_tools_run_the_named_candidates() -> anyhow::Result<()> {
    over_mcp(false).await
}

#[tokio::test]
async fn stdio_tools_run_the_named_candidates() -> anyhow::Result<()> {
    over_mcp(true).await
}

fn shell(args: &[&str], record_as: &str) -> WorkerCommandStep {
    WorkerCommandStep {
        args: args.iter().map(|argument| (*argument).to_owned()).collect(),
        record_as: Some(record_as.into()),
        ..WorkerCommandStep::default()
    }
}

#[tokio::test]
async fn shell_commands_run_the_named_candidates() -> anyhow::Result<()> {
    let channel = Channel {
        mcp_http: false,
        mcp_stdio: false,
        argument: "with `--candidate '<name>'`",
    };
    Box::pin(candidates_run_what_they_were_given(channel, |gate| {
        let alpha = ["delegate", "--task", "alpha task", "--label", "alpha"];
        let mut steps = vec![
            Step::WorkerCommand(WorkerCommandStep {
                expect_success: false,
                expect_stderr_contains: Some(OFFERED_LIST.into()),
                ..shell(&alpha, "refused")
            }),
            Step::WorkerCommand(shell(
                &[&alpha[..], &["--candidate", SMALL]].concat(),
                "alpha",
            )),
            Step::WorkerCommand(shell(
                &["delegate", "--tasks-json", &batch().to_string()],
                "batch",
            )),
        ];
        steps.extend(release_and_wait(gate));
        steps.push(finish());
        vec![script(steps)]
    }))
    .await?;
    Ok(())
}

fn block(action: &Value) -> Step {
    text(format!("```acpc-delegate\n{action}\n```"))
}

#[tokio::test]
async fn text_blocks_run_the_named_candidates() -> anyhow::Result<()> {
    let channel = Channel {
        mcp_http: false,
        mcp_stdio: false,
        argument: "with `--candidate '<name>'`",
    };
    Box::pin(candidates_run_what_they_were_given(channel, |gate| {
        let mut last = vec![Step::ExpectPromptContains {
            text: "\"ok\":true".into(),
        }];
        last.extend(release_and_wait(gate));
        last.push(finish());
        vec![
            script(vec![
                block(&json!({"action":"delegate","tasks":[{"label":"alpha","task":"alpha task"}]})),
                finish(),
            ]),
            script(vec![
                Step::ExpectPromptContains {
                    text: "Nothing was started".into(),
                },
                block(&json!({"actions":[
                    {"action":"delegate","tasks":[{"label":"alpha","task":"alpha task","candidate":SMALL}]},
                    {"action":"delegate","tasks":batch()},
                ]})),
                finish(),
            ]),
            script(last),
        ]
    }))
    .await?;
    Ok(())
}

const BRACKETS: &str = "org/größe:v1[effort=low,fast]";
const QUOTES: &str = "模型 \"new\" 'x'";

async fn two_named_models_run(mcp_http: bool, mut steps: Vec<Step>) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, mcp_http, false);
    if !mcp_http {
        lead.expect_delegation_env = None;
    }
    steps.push(finish());
    lead.prompts = vec![script(steps), script(vec![text(FINAL), finish()])];
    lead.repeat_last_prompt = true;
    world.seed_fake_harness_as("lead", &lead, true);
    let (mut worker, worker_log, _) =
        orchestration_capability_scenario(&world, "worker", FakeVersion::V1, false, false, false);
    worker.controls.models = [BRACKETS, QUOTES].map(model).to_vec();
    worker.controls.current_model = BRACKETS.into();
    worker.prompts = vec![script(vec![text("answered"), finish()])];
    world.seed_fake_harness_as("worker", &worker, false);
    let candidates = [BRACKETS, QUOTES].map(|model| format!("harness=worker,model={model}"));
    let saved = world
        .run(
            &[
                "fusion",
                "set",
                "--mode",
                "2-tier",
                "--lead",
                "lead",
                "--worker-candidate",
                &candidates[0],
                "--worker-candidate",
                &candidates[1],
                "--allow-automated-workers",
                "true",
            ],
            15,
        )
        .await;
    assert!(saved.success(), "{}", saved.stderr);
    let completed = run_lead(&world).await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(
        started_assignments(&world).await?,
        [
            started("alpha", "worker", Some(BRACKETS), 1),
            started("beta", "worker", Some(QUOTES), 1),
        ]
    );
    assert_logs_clean(&[lead_log, worker_log]);
    Ok(())
}

#[tokio::test]
async fn every_channel_understands_names_with_special_characters() -> anyhow::Result<()> {
    let names = [BRACKETS, QUOTES].map(|model| format!("worker/{model}"));
    let in_shell = shell(
        &[
            "delegate",
            "--task",
            "alpha task",
            "--label",
            "alpha",
            "--candidate",
            &names[0],
        ],
        "alpha",
    );
    let as_json = json!([{"label":"beta","task":"beta task","candidate":names[1]}]);
    let channels = [
        (
            true,
            vec![
                delegate(
                    json!({"tasks":[{"label":"alpha","task":"alpha task","candidate":names[0]}]}),
                    "alpha",
                ),
                delegate(json!({"tasks":as_json}), "beta"),
            ],
        ),
        (
            false,
            vec![
                Step::WorkerCommand(in_shell),
                Step::WorkerCommand(shell(
                    &["delegate", "--tasks-json", &as_json.to_string()],
                    "beta",
                )),
            ],
        ),
        (
            false,
            vec![block(&json!({"actions":[
                {"action":"delegate","tasks":[{"label":"alpha","task":"alpha task","candidate":names[0]}]},
                {"action":"delegate","tasks":as_json},
            ]}))],
        ),
    ];
    for (mcp_http, steps) in channels {
        two_named_models_run(mcp_http, steps).await?;
    }
    Ok(())
}
