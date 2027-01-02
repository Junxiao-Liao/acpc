use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, McpRequestStep, PermissionStep, PromptScript, Scenario, Step,
    finish, text,
};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_scenario, prompt_file, read_jsonl,
};
use serde_json::{Value, json};

use crate::candidates::support::{FINAL, delegate, join_and_finish, row, script};

const ROOT: &str = "limit the tools of the fixture worker";
const WORKER: [&str; 3] = ["--worker", "worker", "--allow-automated-workers"];

fn tool_request(kind: &str, input: &Value, refused: bool) -> Step {
    Step::Permission(PermissionStep {
        id: format!("{kind} call"),
        title: format!("{kind} call"),
        tool_call: Some(json!({
            "toolCallId":format!("{kind} call"),
            "title":format!("{kind} call"),
            "kind":kind,
            "rawInput":input
        })),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(if refused { "deny" } else { "once" }.into()),
        expect_reason_contains: refused.then(|| format!("does not allow the tool \"{kind}\"")),
        ..PermissionStep::default()
    })
}

fn tool_update(kind: &str, status: &str) -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate":"tool_call",
            "toolCallId":format!("{kind} call"),
            "title":format!("{kind} call"),
            "kind":kind,
            "status":status
        }),
    }
}

fn sees(text: &str) -> Step {
    Step::ExpectPromptContains { text: text.into() }
}

fn outcomes(records: &std::path::Path) -> Vec<Value> {
    read_jsonl(records)
        .into_iter()
        .filter(|row| row["kind"] == "join")
        .map(|row| row["outcomes"][0].clone())
        .collect()
}

#[tokio::test]
async fn a_denied_tool_is_refused_even_when_the_user_allowed_it() {
    let world = AcpcWorld::new();
    let notes = world.workspace.join("notes.txt");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            Step::McpRequest(McpRequestStep {
                method: "tools/call".into(),
                params: json!({
                    "name":"delegate",
                    "arguments":{"tasks":[{"task":"write notes","denied_tools":["editing"]}]}
                }),
                record_as: Some("unknown".into()),
                expect_error: true,
                ..McpRequestStep::default()
            }),
            delegate(
                json!({"tasks":[{"label":"helper","task":"write notes","denied_tools":["edit"]}]}),
                "delegated",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![script(vec![
        sees("Not allowed: edit"),
        sees("write notes"),
        tool_update("edit", "in_progress"),
        tool_request("edit", &json!({"path":notes}), true),
        Step::Delay { ms: 2500 },
        tool_update("read", "completed"),
        text("left the notes alone"),
        finish(),
    ])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let flags: Vec<&str> = WORKER.into_iter().chain(["--allow-write"]).collect();
    let completed = world.prompt_extra("lead", ROOT, &flags).await;
    assert!(completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, FINAL);
    let rows = read_jsonl(&lead_records);
    let unknown = row(&rows, "unknown").to_string();
    assert!(
        unknown.contains("does not know the tool 'editing'"),
        "{unknown}"
    );
    let finished = &outcomes(&lead_records)[0];
    assert_eq!(finished["status"], "done", "{finished}");
    assert_logs_clean(&[lead_log, worker_log]);
}

fn resume_after_failure() -> PromptScript {
    script(vec![
        Step::GoOnWhenEveryAgentReported,
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes".into(),
            save_as: "outcomes".into(),
        }),
        Step::Record {
            kind: "join".into(),
            data: json!({"outcomes":"{{var:outcomes}}"}),
        },
        Step::ExtractPrompt(ExtractPromptStep {
            pointer: "/outcomes/0/handle".into(),
            save_as: "handle".into(),
        }),
        delegate(
            json!({"tasks":[{"resume_handle":"{{var:handle}}","task":"go on","allowed_tools":["read","execute"]}]}),
            "resumed",
        ),
        finish(),
    ])
}

fn resumed_prompt(limits: &str) -> String {
    let brief = prompt_file("delegation/tool_limits.md").replace("{{limits}}", limits);
    let continuation =
        prompt_file("delegation/resume_continuation.md").replace("{{guidance}}", "go on");
    format!("{}\n\n{continuation}", brief.trim_end())
        .trim()
        .to_owned()
}

fn unasked_call(id: &str, status: &str) -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate":"tool_call",
            "toolCallId":id,
            "title":"make",
            "kind":"execute",
            "status":status
        }),
    }
}

fn runs_without_asking(told: &str, calls: &[&str], status: &str) -> PromptScript {
    let calls = calls.iter().map(|id| unasked_call(id, status));
    script(
        std::iter::once(sees(told))
            .chain(calls)
            .chain([Step::WaitCancel, finish()])
            .collect(),
    )
}

const TOLD_FIRST: &str = "Allowed, nothing else: read, search";
const TOLD_AFTER_THE_CALL: &str = "does not allow the tool \"execute\"";

async fn run_limited_worker(
    lead_goes_on: Vec<PromptScript>,
    configure: impl FnOnce(&mut Scenario),
) -> Vec<Value> {
    let world = AcpcWorld::new();
    let (mut lead, _, lead_records) = orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![script(vec![
        delegate(
            json!({"tasks":[{"label":"helper","task":"only look","allowed_tools":["read","search"]}]}),
            "delegated",
        ),
        finish(),
    ])];
    lead.prompts.extend(lead_goes_on);
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompt_at_most_once = false;
    configure(&mut worker);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world.prompt_extra("lead", ROOT, &WORKER).await;
    assert!(completed.success(), "{completed:?}");
    assert_logs_clean(&[worker_log]);
    outcomes(&lead_records)
}

#[tokio::test]
async fn an_agent_that_runs_a_denied_tool_is_told_once_and_goes_on() {
    for status in ["in_progress", "completed"] {
        let ended = run_limited_worker(vec![join_and_finish()], |worker| {
            worker.prompts = vec![
                runs_without_asking(TOLD_FIRST, &["first", "at the same time"], status),
                script(vec![
                    sees(TOLD_AFTER_THE_CALL),
                    unasked_call("first", "completed"),
                    tool_update("read", "completed"),
                    text("looked without running anything"),
                    finish(),
                ]),
            ];
        })
        .await;
        assert_eq!(ended[0]["status"], "done", "{status}: {ended:?}");
        let report = ended[0]["report"].as_str().unwrap_or_default();
        assert_eq!(report, "looked without running anything", "{status}");
    }
}

#[tokio::test]
async fn an_agent_that_runs_a_denied_tool_again_is_stopped() {
    let resumed = (
        resumed_prompt("Allowed, nothing else: read"),
        vec![script(vec![
            tool_request("execute", &json!({"command":"make"}), true),
            text("looked without running anything"),
            finish(),
        ])],
    );
    let ended = run_limited_worker(vec![resume_after_failure(), join_and_finish()], |worker| {
        worker.prompts = vec![
            runs_without_asking(TOLD_FIRST, &["first"], "in_progress"),
            runs_without_asking(TOLD_AFTER_THE_CALL, &["second"], "completed"),
        ];
        worker.prompts_by_task = [resumed].into();
    })
    .await;
    assert_eq!(ended[0]["status"], "failed", "{ended:?}");
    let report = ended[0]["report"].as_str().unwrap_or_default();
    assert!(report.contains("ran the tool \"execute\""), "{report}");
    assert_eq!(ended[1]["status"], "done", "{ended:?}");
}

#[tokio::test]
async fn limits_hold_for_the_agents_that_a_limited_agent_starts() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V1, true);
    lead.prompts = vec![
        script(vec![
            delegate(
                json!({"tasks":[{"label":"middle","task":"plan it","denied_tools":["execute"]}]}),
                "delegated",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut middle, middle_log, middle_records) =
        orchestration_scenario(&world, "middle", FakeVersion::V1, true);
    middle.prompts = vec![
        script(vec![
            sees("Not allowed: execute"),
            delegate(
                json!({"tasks":[{"label":"worker","task":"build it","allowed_tools":["read","execute"]}]}),
                "delegated",
            ),
            finish(),
        ]),
        join_and_finish(),
    ];
    let (mut worker, worker_log, _) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    let written_as_text = json!({"operation":json!({"command":"make"}).to_string()});
    worker.prompts = vec![script(vec![
        sees("Not allowed: execute"),
        tool_request("execute", &json!({"command":"make"}), true),
        Step::Permission(PermissionStep {
            id: "unnamed call".into(),
            title: "make".into(),
            tool_call: Some(
                json!({"toolCallId":"unnamed call","title":"make","rawInput":written_as_text}),
            ),
            expect_outcome: Some("selected".into()),
            expect_option_id: Some("deny".into()),
            expect_reason_contains: Some("does not allow the tool \"execute\"".into()),
            ..PermissionStep::default()
        }),
        text("could not build"),
        finish(),
    ])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("middle", &middle, false);
    world.seed_fake_harness_as("worker", &worker, false);
    let flags: Vec<&str> = ["--middle", "middle"].into_iter().chain(WORKER).collect();
    let completed = world.prompt_extra("lead", ROOT, &flags).await;
    assert!(completed.success(), "{completed:?}");
    for records in [&lead_records, &middle_records] {
        assert_eq!(outcomes(records)[0]["status"], "done");
    }
    assert_logs_clean(&[lead_log, middle_log, worker_log]);
    Ok(())
}
