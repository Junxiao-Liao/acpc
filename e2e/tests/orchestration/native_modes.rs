use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{
    FakeOptionSpec, FakeVersion, McpCallStep, PromptScript, Scenario, Step, finish, text,
};
use acpc_e2e::orchestration_support::{assert_logs_clean, orchestration_scenario, read_jsonl};
use serde_json::json;

const TASK: &str = "describe the fixture";
const REPORT: &str = "worker described the fixture";
const FINAL: &str = "lead relayed the description";
const MODE_NOT_ENFORCED: &str = "this harness has no mode that asks for approval";

fn with_modes(mut scenario: Scenario, modes: &[(&str, &str)], current: &str) -> Scenario {
    scenario.record_config_options = true;
    scenario.controls.modes = modes
        .iter()
        .map(|(value, name)| FakeOptionSpec {
            value: (*value).into(),
            name: (*name).into(),
            description: None,
            group: None,
        })
        .collect();
    scenario.controls.current_mode = current.into();
    scenario
}

fn script(steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: None,
        ack: None,
        steps,
    }
}

fn selected_modes(path: &std::path::Path) -> Vec<String> {
    read_jsonl(path)
        .iter()
        .filter(|row| row["kind"] == "set_config" && row["config"] == "mode")
        .filter_map(|row| row["value"].as_str().map(str::to_owned))
        .collect()
}

#[tokio::test]
async fn lead_and_worker_run_without_an_approval_mode_of_their_own() {
    let world = AcpcWorld::new();
    let modes = [("build", "Build"), ("plan", "Plan")];
    let (lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    let mut lead = with_modes(lead, &modes, "build");
    lead.prompts = vec![
        script(vec![
            Step::McpCall(McpCallStep {
                tool: "delegate".into(),
                arguments: json!({"label":"helper","task":TASK}),
                ..McpCallStep::default()
            }),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains {
                text: REPORT.into(),
            },
            text(FINAL),
            finish(),
        ]),
    ];
    let (worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V2, false);
    let mut worker = with_modes(worker, &modes, "plan");
    worker.prompts = vec![script(vec![text(REPORT), finish()])];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "relay the fixture",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(
        completed.success(),
        "orchestration without native approval modes failed: {}",
        completed.stderr
    );
    assert!(completed.stdout.contains(FINAL), "{}", completed.stdout);
    assert!(
        !completed.stderr.contains(MODE_NOT_ENFORCED),
        "{}",
        completed.stderr
    );
    assert_logs_clean(&[lead_log, worker_log]);
    assert_eq!(selected_modes(&lead_records), Vec::<String>::new());
    assert_eq!(
        selected_modes(&worker_records),
        ["build"],
        "a worker started in plan mode was not moved to a working mode"
    );
}

#[tokio::test]
async fn one_shot_run_says_when_the_harness_never_asks_for_approval() {
    let world = AcpcWorld::new();
    let (lead, log, records) = orchestration_scenario(&world, "lead", FakeVersion::V2, false);
    let mut lead = with_modes(
        lead,
        &[("auto", "Agent"), ("full-access", "Full Access")],
        "full-access",
    );
    lead.prompts = vec![script(vec![text(FINAL), finish()])];
    world.seed_fake_harness_as("lead", &lead, true);
    let completed = world.prompt("lead", "answer directly").await;
    assert!(
        completed.success(),
        "one-shot run without an asking mode failed: {}",
        completed.stderr
    );
    assert_eq!(completed.stdout.trim(), FINAL);
    assert!(
        completed.stderr.contains(MODE_NOT_ENFORCED) && completed.stderr.contains("'auto'"),
        "the mode in force was not reported: {}",
        completed.stderr
    );
    assert_logs_clean(&[log]);
    assert_eq!(
        selected_modes(&records),
        ["auto"],
        "the strictest advertised mode was not selected"
    );
}
