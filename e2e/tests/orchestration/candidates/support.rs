use std::path::{Path, PathBuf};

use acpc_core::{ConcurrencyLimit, TierCandidate, TierMode};
use acpc_e2e::acpc_world::{AcpcWorld, Completed};
use acpc_e2e::db_fixtures as db;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeModelSpec, FakeVersion, McpCallStep, PromptScript, Step, finish, text,
};
use acpc_e2e::orchestration_support::{orchestration_scenario, simple_join_worker};
use acpc_e2e::process::CliSession;
use serde_json::{Value, json};

pub const ROOT: &str = "root task";
pub const FINAL: &str = "all agents answered";
pub const SMALL: &str = "worker/small";
pub const LARGE: &str = "worker/large";
pub const OTHER: &str = "other";
pub const OFFERED_LIST: &str =
    "- worker/small (intelligence 3)\n- other (intelligence 5)\n- worker/large (intelligence 9)";

pub fn candidate(harness_id: &str, model: Option<&str>, intelligence: u8) -> TierCandidate {
    TierCandidate {
        intelligence,
        ..TierCandidate::new(harness_id).with_model(model.map(str::to_owned))
    }
}

pub fn offered_workers() -> Vec<TierCandidate> {
    vec![
        candidate("worker", Some("small"), 3),
        candidate("worker", Some("large"), 9),
        candidate("other", None, 5),
    ]
}

pub fn limit(harness_id: &str, model_id: Option<&str>, max_concurrent: u32) -> ConcurrencyLimit {
    ConcurrencyLimit {
        harness_id: harness_id.to_owned(),
        model_id: model_id.map(str::to_owned),
        max_concurrent,
    }
}

pub async fn save_limits(world: &AcpcWorld, limits: Vec<ConcurrencyLimit>) -> anyhow::Result<()> {
    let store = db::open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.concurrency_limits = limits;
    store.save_tier_setup(setup, Vec::new(), None).await?;
    Ok(())
}

pub async fn save_candidates(
    world: &AcpcWorld,
    middle: Vec<TierCandidate>,
    worker: Vec<TierCandidate>,
) -> anyhow::Result<()> {
    let store = db::open_store(&world.data_dir).await?;
    let mut setup = store.load_tier_setup().await?;
    setup.tier_mode = if middle.is_empty() {
        TierMode::TwoTier
    } else {
        TierMode::ThreeTier
    };
    setup.lead_harness = Some("lead".to_owned());
    setup.middle_candidates = middle;
    setup.worker_candidates = worker;
    setup.allow_automated_workers = true;
    store.save_tier_setup(setup, Vec::new(), None).await?;
    Ok(())
}

pub fn seed_offered_workers(world: &AcpcWorld, script: &PromptScript) -> [PathBuf; 2] {
    ["worker", "other"].map(|role| {
        let (mut scenario, log, _) = orchestration_scenario(world, role, FakeVersion::V1, false);
        if role == "worker" {
            scenario.controls.models = ["small", "large"].map(model).to_vec();
            scenario.controls.current_model = "small".into();
        }
        scenario.prompts = vec![script.clone()];
        world.seed_fake_harness_as(role, &scenario, false);
        log
    })
}

pub fn seed_answering_workers(world: &AcpcWorld, gate: &Path) -> [PathBuf; 2] {
    seed_offered_workers(world, &simple_join_worker(gate))
}

pub fn model(id: &str) -> FakeModelSpec {
    FakeModelSpec {
        id: id.into(),
        name: id.into(),
        description: None,
    }
}

pub fn delegate(arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments,
        record_as: Some(record_as.into()),
        ..McpCallStep::default()
    })
}

pub fn refused_delegate(arguments: Value, record_as: &str) -> Step {
    Step::McpCall(McpCallStep {
        tool: "delegate".into(),
        arguments,
        record_as: Some(record_as.into()),
        expect_error: true,
        ..McpCallStep::default()
    })
}

pub fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

pub fn join_and_finish() -> PromptScript {
    script(vec![
        Step::ExpectPromptContains {
            text: "ACPC SUBAGENT UPDATE".into(),
        },
        Step::GoOnWhenEveryAgentReported,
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
    ])
}

pub async fn run_lead(world: &AcpcWorld) -> Completed {
    world.prompt_extra("lead", ROOT, &[]).await
}

pub fn row<'a>(rows: &'a [Value], kind: &str) -> &'a Value {
    rows.iter()
        .find(|row| row["kind"] == kind)
        .unwrap_or_else(|| panic!("{kind} record missing: {rows:#?}"))
}

#[derive(Debug, PartialEq, Eq)]
pub struct StartedAssignment {
    pub worker: String,
    pub harness: String,
    pub model: Option<String>,
    pub attempt: i64,
}

pub fn started(
    worker: &str,
    harness: &str,
    model: Option<&str>,
    attempt: i64,
) -> StartedAssignment {
    StartedAssignment {
        worker: worker.to_owned(),
        harness: harness.to_owned(),
        model: model.map(str::to_owned),
        attempt,
    }
}

pub async fn started_assignments(world: &AcpcWorld) -> anyhow::Result<Vec<StartedAssignment>> {
    let connection = db::connect(&world.data_dir).await?;
    let rows = connection
        .query(
            "SELECT worker_name, harness_id, model_id, attempt FROM subagent_assignments \
             ORDER BY worker_name",
            (),
        )
        .await?;
    let mut assignments = Vec::new();
    for row in rows {
        assignments.push(StartedAssignment {
            worker: row.get(0)?,
            harness: row.get(1)?,
            model: row.get(2)?,
            attempt: row.get(3)?,
        });
    }
    Ok(assignments)
}

pub async fn auto_mode_session(world: &AcpcWorld) -> anyhow::Result<CliSession> {
    let store = db::open_store(&world.data_dir).await?;
    let mut settings = store.load_settings().await?;
    "auto".clone_into(&mut settings.approval_mode);
    store.save_settings(&settings).await?;
    drop(store);
    let mut command = world.command();
    command
        .current_dir(&world.workspace)
        .args(["--plain", "--harness", "lead"]);
    let mut session = CliSession::spawn_command(command)?;
    session.wait_session_id(10).await?;
    session.send_line(ROOT).await?;
    Ok(session)
}

pub fn meet(world: &AcpcWorld, own: &str, other: &str) -> PromptScript {
    script(vec![
        Step::WriteFile {
            path: world.path(own).display().to_string(),
            content: "here".into(),
        },
        Step::WaitFile {
            path: world.path(other).display().to_string(),
            timeout_ms: Some(10_000),
        },
        text("answered"),
        finish(),
    ])
}
