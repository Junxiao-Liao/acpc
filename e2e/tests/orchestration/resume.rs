use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario, read_jsonl,
    role_paths,
};
use acpc_e2e::{
    acpc_world::{AcpcWorld, harness_is_closed},
    fake_acp_spec::{
        AttachScript, ExtractPromptStep, FakeVersion, PermissionStep, PromptScript, Step,
        WorkerCommandStep, finish, text,
    },
};
use acpc_protocol::orchestration::{AssignmentOutcomeStatus, DelegateOutput, SubagentOutcome};
use anyhow::Context;
use serde_json::{Value, json};

const FIRST: &str = "first root task";
const NEXT: &str = "follow-up root task";
const TASK: &str = "bounded fixture work";
const ANSWER: &str = "worker fixture report";
const FINAL: &str = "lead fixture answer";
const NATIVE: &str = "resumable-orchestrated-lead";
const WORKER_FLAGS: [&str; 3] = ["--worker", "worker", "--allow-automated-workers"];

fn rows_of<'a>(rows: &'a [Value], kind: &'a str) -> impl Iterator<Item = &'a Value> {
    rows.iter().filter(move |row| row["kind"] == kind)
}

fn native_attach_script(version: FakeVersion, marker: &std::path::Path) -> AttachScript {
    AttachScript {
        require_file: Some(marker.display().to_string()),
        expect_session_id: Some(NATIVE.into()),
        forbid_replay_from: true,
        steps: match version {
            FakeVersion::V1 => vec![text("history emitted only on native attach"), finish()],
            FakeVersion::V2 => vec![
                Step::State {
                    state: "idle".into(),
                    stop_reason: None,
                },
                finish(),
            ],
        },
        ..AttachScript::default()
    }
}

fn ipc_lead_prompts(version: FakeVersion) -> Vec<PromptScript> {
    let (helper, args, stdin) = match version {
        FakeVersion::V1 => (
            format!("acpc-worker delegate --task '{TASK}' --label helper"),
            vec![
                "delegate".into(),
                "--task".into(),
                TASK.into(),
                "--label".into(),
                "helper".into(),
            ],
            None,
        ),
        FakeVersion::V2 => (
            "acpc-worker delegate --stdin".into(),
            vec!["delegate".into(), "--stdin".into()],
            Some(json!({"label":"helper","task":TASK}).to_string()),
        ),
    };
    vec![
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::Permission(PermissionStep {
                    id: "fixture-ipc".into(),
                    title: "Run delegation helper".into(),
                    command: Some(helper),
                    expect_outcome: Some("selected".into()),
                    expect_option_id: Some("once".into()),
                    ..PermissionStep::default()
                }),
                Step::WorkerCommand(WorkerCommandStep {
                    args,
                    stdin,
                    record_as: Some("delegate".into()),
                    ..WorkerCommandStep::default()
                }),
                finish(),
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::ExtractPrompt(ExtractPromptStep {
                    pointer: "/outcomes".into(),
                    save_as: "outcomes".into(),
                }),
                Step::Record {
                    kind: "join".into(),
                    data: json!({"outcomes":"{{var:outcomes}}"}),
                },
                text(FINAL),
                finish(),
            ],
        },
    ]
}

async fn assert_workers_need_opt_in(world: &AcpcWorld) {
    let rejected = world
        .prompt_extra("lead", FIRST, &["--worker", "worker"])
        .await;
    assert!(!rejected.success());
    assert!(
        rejected.stderr.contains("allow-automated-workers"),
        "{rejected:?}"
    );
    for role in ["lead", "worker"] {
        assert!(
            !role_paths(world, role).2.exists(),
            "{role} launched before opt-in"
        );
    }
}

fn assert_native_attach(
    lead: &[Value],
    version: FakeVersion,
    cwd: &std::path::Path,
) -> anyhow::Result<()> {
    let opened: Vec<_> = rows_of(lead, "session_new").collect();
    let attached: Vec<_> = rows_of(lead, "session_attach").collect();
    assert_eq!(opened.len(), 1);
    assert_eq!(attached.len(), 1);
    let attached = attached[0];
    let (method, servers) = match version {
        FakeVersion::V1 => ("session/load", true),
        FakeVersion::V2 => ("session/resume", false),
    };
    assert_eq!(attached["method"], method);
    assert_eq!(attached["session_id"], NATIVE);
    assert_eq!(
        attached["cwd"].as_str().map(std::path::Path::new),
        Some(cwd)
    );
    assert_eq!(attached["mcp_servers_present"], servers);
    assert_eq!(attached["mcp_servers"], json!([]));
    assert_eq!(attached["system_prompt_mode"], "append");
    assert_eq!(attached["system_text"], opened[0]["system_text"]);
    let hint = attached["system_text"]
        .as_str()
        .context("missing delegation prompt")?;
    assert_eq!(hint.matches("You are the lead:").count(), 1);
    assert_eq!(hint.matches("delegate --task").count(), 1);
    Ok(())
}

fn assert_delegations_joined(lead: &[Value]) -> anyhow::Result<()> {
    let delegations: Vec<_> = rows_of(lead, "delegate")
        .map(|row| {
            serde_json::from_str::<DelegateOutput>(
                row["stdout"]
                    .as_str()
                    .context("missing IPC delegation response")?,
            )
            .map_err(anyhow::Error::from)
        })
        .collect::<anyhow::Result<_>>()?;
    let joins: Vec<_> = rows_of(lead, "join")
        .map(|row| serde_json::from_value::<Vec<SubagentOutcome>>(row["outcomes"].clone()))
        .collect::<Result<_, _>>()?;
    assert_eq!(delegations.len(), 2);
    assert_eq!(joins.len(), 2);
    for (starting, joined) in delegations.iter().zip(&joins) {
        assert_eq!(starting.delegated.len(), 1);
        assert_eq!(joined.len(), 1);
        assert_eq!(starting.delegated[0].handle, joined[0].handle);
        assert_eq!(joined[0].status, AssignmentOutcomeStatus::Done);
        assert_eq!(joined[0].report, ANSWER);
    }
    assert_ne!(joins[0][0].handle, joins[1][0].handle);
    Ok(())
}

fn assert_prompts_kept_native_session(lead: &[Value]) {
    let prompts: Vec<_> = rows_of(lead, "prompt").collect();
    assert_eq!(prompts.len(), 4);
    for (index, text) in [(0, FIRST), (2, NEXT)] {
        assert_eq!(prompts[index]["text"], text);
        assert_eq!(prompts[index]["session_id"], NATIVE);
    }
}

async fn resume(version: FakeVersion) -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("must-attach");
    let (mut lead, lead_log, lead_records) =
        orchestration_capability_scenario(&world, "lead", version, true, false, false);
    lead.session_id = NATIVE.into();
    lead.capabilities.load = true;
    lead.expect_delegation_env = None;
    lead.forbid_new_when_file = Some(marker.display().to_string());
    lead.attach = Some(native_attach_script(version, &marker));
    lead.prompts = ipc_lead_prompts(version);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![PromptScript {
        expect_text: Some(TASK.into()),
        ack: None,
        steps: vec![text(ANSWER), finish()],
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    if version == FakeVersion::V1 {
        assert_workers_need_opt_in(&world).await;
    }
    let first = world.prompt_extra("lead", FIRST, &WORKER_FLAGS).await;
    assert!(first.success(), "initial turn: {first:?}");
    assert_eq!(first.stdout.trim(), FINAL);
    let id = first.session_id().context("missing initial logical ID")?;
    let before = world.replay_events(&id, None).await;
    std::fs::write(&marker, [])?;
    let resumed = world
        .run_in(
            &[
                "--resume",
                &id,
                "--prompt",
                NEXT,
                WORKER_FLAGS[0],
                WORKER_FLAGS[1],
                WORKER_FLAGS[2],
            ],
            &world.workspace,
            15,
        )
        .await;
    assert!(resumed.success(), "resume turn: {resumed:?}");
    assert_eq!(resumed.stdout.trim(), FINAL);
    assert_eq!(resumed.session_id().as_deref(), Some(id.as_str()));
    assert_logs_clean(&[lead_log, worker_log]);
    let lead = read_jsonl(&lead_records);
    assert_native_attach(&lead, version, &world.workspace.canonicalize()?)?;
    assert_prompts_kept_native_session(&lead);
    assert_delegations_joined(&lead)?;
    let worker = read_jsonl(&worker_records);
    assert_eq!(
        rows_of(&worker, "prompt")
            .map(|row| row["text"].as_str())
            .collect::<Vec<_>>(),
        [Some(TASK), Some(TASK)]
    );
    assert!(harness_is_closed(&role_paths(&world, "worker").2));
    let after = world.replay_events(&id, None).await;
    assert!(after.starts_with(&before));
    assert_eq!(rows_of(&after, "harness_bound").count(), 1);
    assert_eq!(rows_of(&after, "prompt_finished").count(), 2);
    assert!(
        !after
            .iter()
            .any(|row| row["update"]["content"]["text"] == "history emitted only on native attach")
    );
    Ok(())
}

#[tokio::test]
async fn v1_load_reestablishes_ipc_delegation() -> anyhow::Result<()> {
    resume(FakeVersion::V1).await
}

#[tokio::test]
async fn v2_resume_reestablishes_ipc_delegation() -> anyhow::Result<()> {
    resume(FakeVersion::V2).await
}
