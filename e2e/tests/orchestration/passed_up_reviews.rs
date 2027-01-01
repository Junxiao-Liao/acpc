use std::path::Path;

use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpCallStep, PermissionStep, PromptScript, Step, finish, text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, offer_native_auto_mode, orchestration_scenario, read_jsonl,
};
use acpc_e2e::process::wait_for_path;
use serde_json::{Value, json};

use crate::candidates::support::{
    FINAL, auto_mode_session, candidate, delegate, row, save_candidates, script,
};

const PERMISSION: &str = "Run fixture command";

fn pass_review_up() -> PromptScript {
    script(vec![
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/reviews/0/ticket".into(),
            save_as: "ticket".into(),
        }),
        Step::McpCall(McpCallStep {
            tool: "resolve_subagent_review".into(),
            arguments: json!({
                "ticket":"{{var:ticket}}",
                "response":{"decision":"escalate"}
            }),
            ..McpCallStep::default()
        }),
        finish(),
    ])
}

fn record_running_agents(kind: &str) -> PromptScript {
    script(vec![
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/still_running".into(),
            save_as: "running".into(),
        }),
        Step::Record {
            kind: kind.into(),
            data: json!({"agents":"{{var:running}}"}),
        },
        finish(),
    ])
}

fn answer_after(gate: &Path) -> PromptScript {
    script(vec![
        Step::WaitFile {
            path: gate.display().to_string(),
            timeout_ms: None,
        },
        text("answered"),
        finish(),
    ])
}

fn state_of_asking_agent(records: &Path, kind: &str) -> Value {
    let rows = read_jsonl(records);
    row(&rows, kind)["agents"]
        .as_array()
        .expect("running agents")
        .iter()
        .find(|agent| agent["label"] == "asking")
        .expect("the asking agent still runs")["state"]
        .clone()
}

async fn wait_for_record(records: &Path, kind: &str) -> anyhow::Result<()> {
    for _ in 0..400 {
        if read_jsonl(records).iter().any(|row| row["kind"] == kind) {
            return Ok(());
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    anyhow::bail!("{kind} was never recorded")
}

#[tokio::test]
async fn an_agent_waits_for_a_passed_up_review_only_until_the_user_answers() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let [early, late, last, answered] =
        ["early", "late", "last", "answered"].map(|name| world.path(name));
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    offer_native_auto_mode(&mut lead);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[
                    {"label":"asking","task":"asking part"},
                    {"label":"early","task":"early part"},
                    {"label":"late","task":"late part"},
                ]}),
                "delegated",
            ),
            finish(),
        ]),
        pass_review_up(),
        record_running_agents("while_open"),
        record_running_agents("after_answer"),
        script(vec![text(FINAL), finish()]),
    ];
    let (mut middle, middle_log, _) =
        orchestration_scenario(&world, "middle", FakeVersion::V1, true);
    offer_native_auto_mode(&mut middle);
    middle.prompts_by_task = [
        (
            "asking part".to_owned(),
            vec![
                script(vec![
                    delegate(
                        json!({"tasks":[{"label":"worker","task":"risky task"}]}),
                        "delegated",
                    ),
                    finish(),
                ]),
                pass_review_up(),
                script(vec![text("asked and answered"), finish()]),
            ],
        ),
        ("early part".to_owned(), vec![answer_after(&early)]),
        ("late part".to_owned(), vec![answer_after(&late)]),
    ]
    .into();
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![
        Step::Permission(PermissionStep {
            id: "risky".into(),
            title: PERMISSION.into(),
            command: Some("echo fixture".into()),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some("once".into()),
            ..PermissionStep::default()
        }),
        Step::WriteFile {
            path: answered.display().to_string(),
            content: "answered".into(),
        },
        Step::WaitFile {
            path: last.display().to_string(),
            timeout_ms: None,
        },
        text("done"),
        finish(),
    ])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    save_candidates(
        &world,
        vec![candidate("middle", None, 5)],
        vec![candidate("worker", None, 5)],
    )
    .await?;
    let mut session = auto_mode_session(&world).await?;
    session
        .wait_stderr(&format!("Approval: {PERMISSION}"), 1, 15)
        .await?;
    std::fs::write(&early, "now")?;
    wait_for_record(&lead_records, "while_open").await?;
    session.send_line("/approve").await?;
    wait_for_path(&answered, 10).await?;
    std::fs::write(&late, "now")?;
    wait_for_record(&lead_records, "after_answer").await?;
    std::fs::write(&last, "now")?;
    session.wait_stdout(FINAL, 1, 15).await?;
    assert!(session.wait_exit(10).await?.success());
    assert_eq!(
        state_of_asking_agent(&lead_records, "while_open"),
        "waiting_for_review"
    );
    assert_eq!(
        state_of_asking_agent(&lead_records, "after_answer"),
        "running"
    );
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    Ok(())
}
