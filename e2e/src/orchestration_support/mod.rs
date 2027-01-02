pub mod research;
pub mod surface;
pub mod validation;

use std::path::{Path, PathBuf};

use crate::acpc_world::{AcpcWorld, standard_scenario};
use crate::fake_acp_spec::{FakeOptionSpec, FakeVersion, Scenario, Step};
use serde_json::Value;

pub fn role_paths(world: &AcpcWorld, role: &str) -> (PathBuf, PathBuf, PathBuf) {
    (
        world.path(&format!("{role}.log")),
        world.path(&format!("{role}.jsonl")),
        world.path(&format!("{role}.pid")),
    )
}

pub fn orchestration_scenario(
    world: &AcpcWorld,
    role: &str,
    version: FakeVersion,
    delegates: bool,
) -> (Scenario, PathBuf, PathBuf) {
    orchestration_capability_scenario(world, role, version, delegates, delegates, false)
}

pub fn orchestration_capability_scenario(
    world: &AcpcWorld,
    role: &str,
    version: FakeVersion,
    delegates: bool,
    mcp_http: bool,
    mcp_stdio: bool,
) -> (Scenario, PathBuf, PathBuf) {
    let (log, records, pid) = role_paths(world, role);
    let mut scenario = standard_scenario(world, version);
    scenario.agent_name = role.into();
    scenario.log_file = Some(log.display().to_string());
    scenario.records_file = Some(records.display().to_string());
    scenario.pid_file = Some(pid.display().to_string());
    scenario.record_session_params = true;
    scenario.record_prompts = true;
    scenario.record_environment = true;
    scenario.expect_delegation_env = Some(false);
    scenario.expect_plain_mcp_boundary = !mcp_http && !mcp_stdio;
    scenario.prompt_at_most_once = !delegates;
    scenario.repeat_last_prompt = false;
    scenario.capabilities.system_prompt = true;
    scenario.capabilities.mcp_http = mcp_http;
    scenario.capabilities.mcp_stdio = mcp_stdio;
    scenario.validate_turn_serial = true;
    (scenario, log, records)
}

pub fn offer_native_auto_mode(scenario: &mut Scenario) {
    let mode = |value: &str, name: &str| FakeOptionSpec {
        value: value.into(),
        name: name.into(),
        description: None,
        group: None,
    };
    scenario.controls.modes = vec![mode("manual", "Manual"), mode("auto", "Auto")];
    scenario.controls.current_mode = "manual".into();
}

pub fn read_jsonl(path: &Path) -> Vec<Value> {
    let content = std::fs::read_to_string(path).unwrap_or_default();
    let complete = match content.rfind('\n') {
        Some(end) if end + 1 < content.len() => &content[..end],
        Some(_) => &content[..],
        None if content.trim().is_empty() => "",
        None => "",
    };
    complete
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("fixture record json"))
        .collect()
}

pub fn assert_logs_clean(paths: &[PathBuf]) {
    for path in paths {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        assert!(text.is_empty(), "fixture violation in {path:?}: {text}");
    }
}

pub fn prompt_file(path: &str) -> String {
    std::fs::read_to_string(crate::workspace_root().join("core/prompts").join(path))
        .expect("prompt file")
}

pub fn without_final_date(system_text: &str) -> &str {
    let (before, date) = system_text
        .rsplit_once("\nCurrent date: ")
        .unwrap_or_else(|| panic!("no date line in {system_text:?}"));
    assert!(
        regex::Regex::new(r"^\d{4}-\d{2}-\d{2}$")
            .expect("date regex")
            .is_match(date),
        "the date is not the last line: {system_text:?}"
    );
    before
}

pub fn simple_join_worker(gate: &std::path::Path) -> crate::fake_acp_spec::PromptScript {
    crate::fake_acp_spec::PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::WaitFile {
                path: gate.display().to_string(),
                timeout_ms: Some(10_000),
            },
            Step::Text {
                text: "{{task}} answer".into(),
            },
            Step::Usage {
                used: 41,
                size: 1000,
                cost: Some(crate::fake_acp_spec::CostSpec {
                    amount: 2.0,
                    currency: "USD".into(),
                }),
            },
            Step::WriteFile {
                path: finished_worker_file(gate, "{{task}}"),
                content: "answered".into(),
            },
            Step::Finish { stop_reason: None },
        ],
    }
}

pub fn wait_until_workers_answered(gate: &Path, tasks: &[&str]) -> Vec<Step> {
    tasks
        .iter()
        .map(|task| Step::WaitFile {
            path: finished_worker_file(gate, task),
            timeout_ms: Some(10_000),
        })
        .collect()
}

fn finished_worker_file(gate: &Path, task: &str) -> String {
    format!("{}-finished-{task}", gate.display())
}

pub fn wait_until_stored(world: &AcpcWorld, number_query: String) -> Step {
    Step::WaitUntilStored {
        database: world.data_dir.join("acpc.db").display().to_string(),
        number_query,
    }
}

pub fn wait_until_agent_is(world: &AcpcWorld, label: &str, field: &str, value: &str) -> Step {
    wait_until_stored(
        world,
        format!(
            "SELECT COUNT(*) FROM session_events
            WHERE json_extract(payload, '$.update.sessionUpdate') = 'subagent_update'
                AND json_extract(payload, '$.update.title') = '{label}'
                AND json_extract(payload, '$.update.{field}') = '{value}'"
        ),
    )
}

pub fn wait_until_agents_ended(world: &AcpcWorld, count: usize) -> Step {
    wait_until_stored(
        world,
        format!(
            "SELECT COUNT(*) >= {count} FROM session_events
            WHERE json_extract(payload, '$.update.sessionUpdate') = 'subagent_update'
                AND json_extract(payload, '$.update.state.state') = 'idle'"
        ),
    )
}
