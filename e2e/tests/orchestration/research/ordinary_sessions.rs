use std::path::Path;

use acpc_core::DelegationPolicy;
use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::db_fixtures::open_store;
use acpc_e2e::fake_acp_spec::{
    FakeVersion, McpCallStep, PromptScript, Scenario, Step, WorkerCommandStep, finish, text,
};
use acpc_e2e::orchestration_support::surface::surface_request;
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, read_jsonl, role_paths,
};
use serde_json::{Value, json};

use crate::candidates::support::{
    OTHER, delegate, offered_workers, save_candidates, seed_offered_workers,
};

const RECORDED: &str = include_str!("ordinary_sessions.json");

#[derive(Clone, Copy)]
enum Channel {
    Http,
    Stdio,
    Shell,
}

impl Channel {
    fn delegate(self, task: &str) -> Step {
        match self {
            Self::Http | Self::Stdio => Step::McpCall(McpCallStep {
                tool: "delegate".into(),
                arguments: json!({"tasks":[{"task":task}]}),
                ..McpCallStep::default()
            }),
            Self::Shell => Step::WorkerCommand(WorkerCommandStep {
                args: ["delegate", "--task", task].map(str::to_owned).to_vec(),
                ..WorkerCommandStep::default()
            }),
        }
    }

    fn look(self) -> Vec<Step> {
        match self {
            Self::Http | Self::Stdio => vec![
                surface_request("initialize", "initialize"),
                surface_request("tools/list", "tools"),
            ],
            Self::Shell => Vec::new(),
        }
    }
}

fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        steps,
        ..PromptScript::default()
    }
}

fn delegating(world: &AcpcWorld, role: &str, channel: Channel, task: &str) -> Scenario {
    let (mut scenario, _, _) = orchestration_capability_scenario(
        world,
        role,
        FakeVersion::V1,
        true,
        matches!(channel, Channel::Http),
        matches!(channel, Channel::Stdio),
    );
    if matches!(channel, Channel::Shell) {
        scenario.expect_delegation_env = None;
    }
    let mut first = channel.look();
    first.extend([channel.delegate(task), finish()]);
    scenario.prompts = vec![
        script(first),
        script(vec![text(format!("{role} is done")), finish()]),
    ];
    scenario
}

fn without_random_path(prompt: &str) -> String {
    let prompt = prompt
        .split('`')
        .map(|part| match part.split_once("acpc-worker ") {
            Some((directory, rest)) if directory.starts_with('/') => format!("acpc-worker {rest}"),
            _ => part.to_owned(),
        })
        .collect::<Vec<_>>()
        .join("`");
    if prompt.is_empty() {
        return prompt;
    }
    let pattern = regex::Regex::new(r"Current date: \d{4}-\d{2}-\d{2}").expect("date pattern");
    assert!(
        pattern.is_match(&prompt),
        "session prompt missing Current date line: {prompt:?}"
    );
    pattern
        .replace_all(&prompt, "Current date: <date>")
        .into_owned()
}

fn told(records: &Path) -> Value {
    let rows = read_jsonl(records);
    let row = |kind: &str| rows.iter().find(|row| row["kind"] == kind);
    let session = row("session_new").expect("session/new record");
    json!({
        "prompt": without_random_path(session["system_text"].as_str().expect("system text")),
        "servers": session["mcp_servers"].as_array().map(Vec::len),
        "first_message": row("prompt").map(|row| row["text"].clone()),
        "server_instructions": row("initialize")
            .map(|row| row["response"]["result"]["instructions"].clone()),
        "tools": row("tools").map(|row| row["response"]["result"]["tools"].clone()),
    })
}

fn as_the_lead(lead: &Value, mut told: Value) -> Value {
    for surface in ["tools", "server_instructions"] {
        if !told[surface].is_null() && told[surface] == lead[surface] {
            told[surface] = json!("as the lead");
        }
    }
    told
}

async fn three_tiers(channel: Channel) -> Value {
    let world = AcpcWorld::new();
    let lead = delegating(&world, "lead", channel, "middle task");
    let middle = delegating(&world, "middle", channel, "worker task");
    let (mut worker, _, _) = orchestration_capability_scenario(
        &world,
        "worker",
        FakeVersion::V1,
        false,
        matches!(channel, Channel::Http),
        matches!(channel, Channel::Stdio),
    );
    worker.prompts = vec![script(vec![text("worker is done"), finish()])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    let tiers = [
        "--middle",
        "middle",
        "--worker",
        "worker",
        "--allow-automated-workers",
    ];
    let completed = world.prompt_extra("lead", "root task", &tiers).await;
    assert!(completed.success(), "{}", completed.stderr);
    let roles = ["lead", "middle", "worker"];
    assert_logs_clean(&roles.map(|role| role_paths(&world, role).0));
    let [lead, middle, worker] = roles.map(|role| told(&role_paths(&world, role).1));
    json!({"middle": as_the_lead(&lead, middle), "worker": worker, "lead": lead})
}

async fn required_delegation_to_several_candidates() -> anyhow::Result<Value> {
    let world = AcpcWorld::new();
    let mut lead = delegating(&world, "lead", Channel::Http, "");
    let mut steps = Channel::Http.look();
    steps.extend([
        delegate(
            json!({"tasks":[{"task":"worker task","candidate":OTHER}]}),
            "delegate",
        ),
        finish(),
    ]);
    lead.prompts[0] = script(steps);
    world.seed_fake_harness_as("lead", &lead, true);
    let answer = script(vec![text("worker is done"), finish()]);
    let [_, other_log] = seed_offered_workers(&world, &answer);
    save_candidates(&world, Vec::new(), offered_workers()).await?;
    let store = open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.delegation_policy = DelegationPolicy::Coordinator;
    store.save_tier_setup(setup, Vec::new(), None).await?;
    let completed = world.prompt("lead", "root task").await;
    assert!(completed.success(), "{}", completed.stderr);
    let (lead_log, lead_records, _) = role_paths(&world, "lead");
    assert_logs_clean(&[lead_log, other_log]);
    Ok(told(&lead_records))
}

async fn one_tier() -> Value {
    let world = AcpcWorld::new();
    let (mut only, log, records) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, false, true, true);
    only.prompts = vec![script(vec![text("done"), finish()])];
    world.seed_fake_harness_as("lead", &only, true);
    let completed = world.prompt("lead", "root task").await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_logs_clean(&[log]);
    told(&records)
}

#[tokio::test]
async fn prompts_tools_and_server_instructions_stay_as_they_were_before_research()
-> anyhow::Result<()> {
    let recorded: Value = serde_json::from_str(RECORDED).expect("recorded sessions");
    for (seen, recorded) in [
        (Box::pin(three_tiers(Channel::Http)).await, &recorded["mcp"]),
        (
            Box::pin(three_tiers(Channel::Stdio)).await,
            &recorded["mcp"],
        ),
        (
            Box::pin(three_tiers(Channel::Shell)).await,
            &recorded["shell"],
        ),
        (one_tier().await, &recorded["one_tier"]),
        (
            Box::pin(required_delegation_to_several_candidates()).await?,
            &recorded["required_with_candidates"],
        ),
    ] {
        assert!(
            seen == *recorded,
            "ordinary sessions are told something else than recorded:\n{seen:#}"
        );
    }
    Ok(())
}
