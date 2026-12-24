pub mod surface;
pub mod validation;

use std::path::{Path, PathBuf};

use crate::acpc_world::{AcpcWorld, standard_scenario};
use crate::fake_acp_spec::{FakeVersion, Scenario, Step};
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

#[allow(dead_code)]
pub fn prompt_file(path: &str) -> String {
    std::fs::read_to_string(crate::workspace_root().join("core/prompts").join(path))
        .expect("prompt file")
}

#[allow(dead_code)]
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
            Step::Finish { stop_reason: None },
        ],
    }
}
