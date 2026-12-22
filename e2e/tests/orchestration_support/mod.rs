use std::path::PathBuf;

use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{FakeVersion, McpRequestStep, Scenario, Step};
use serde_json::{Value, json};

pub fn role_paths(world: &AcpcWorld, role: &str) -> (PathBuf, PathBuf, PathBuf) {
    (
        world.path(&format!("{role}.log")),
        world.path(&format!("{role}.jsonl")),
        world.path(&format!("{role}.pid")),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DelegationFixtureChannel {
    McpHttp,
    McpStdio,
    NoMcp,
}

pub fn orchestration_scenario(
    world: &AcpcWorld,
    role: &str,
    version: FakeVersion,
    delegates: bool,
) -> (Scenario, PathBuf, PathBuf) {
    orchestration_channel_scenario(
        world,
        role,
        version,
        if delegates {
            DelegationFixtureChannel::McpHttp
        } else {
            DelegationFixtureChannel::NoMcp
        },
    )
}

pub fn orchestration_channel_scenario(
    world: &AcpcWorld,
    role: &str,
    version: FakeVersion,
    channel: DelegationFixtureChannel,
) -> (Scenario, PathBuf, PathBuf) {
    let delegates = channel != DelegationFixtureChannel::NoMcp;
    let (log, records, pid) = role_paths(world, role);
    let mut scenario = standard_scenario(world, version);
    scenario.agent_name = role.into();
    scenario.log_file = Some(log.display().to_string());
    scenario.records_file = Some(records.display().to_string());
    scenario.pid_file = Some(pid.display().to_string());
    scenario.record_session_params = true;
    scenario.record_prompts = true;
    scenario.expect_delegation_env = Some(false);
    scenario.expect_plain_mcp_boundary = !delegates;
    scenario.prompt_at_most_once = !delegates;
    scenario.repeat_last_prompt = false;
    scenario.capabilities.system_prompt = true;
    scenario.capabilities.mcp_http = channel == DelegationFixtureChannel::McpHttp;
    scenario.capabilities.mcp_stdio = channel == DelegationFixtureChannel::McpStdio;
    scenario.validate_turn_serial = true;
    (scenario, log, records)
}

pub fn read_jsonl(path: &PathBuf) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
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

pub fn surface_request(method: &str, record_as: &str) -> Step {
    Step::McpRequest(McpRequestStep {
        method: method.into(),
        record_as: Some(record_as.into()),
        ..McpRequestStep::default()
    })
}

pub fn prompt_file(path: &str) -> String {
    std::fs::read_to_string(acpc_e2e::workspace_root().join("core/prompts").join(path))
        .expect("prompt file")
}

pub fn tool_copy(name: &str) -> (String, String, Option<String>) {
    let text = prompt_file(&format!("tools/{name}.toml"));
    let parsed: toml::Value = toml::from_str(&text).expect("tool prompt toml");
    let tool = parsed.get("tool").expect("tool section");
    let description = tool
        .get("description")
        .and_then(toml::Value::as_str)
        .expect("tool description")
        .to_owned();
    let instructions = parsed
        .get("server")
        .and_then(|server| server.get("instructions"))
        .and_then(toml::Value::as_str)
        .map(str::to_owned);
    (name.to_owned(), description, instructions)
}

pub fn assert_mcp_surface(lead_rows: &[Value]) {
    let initialize = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("surface_initialize"))
        .expect("surface initialize record");
    let tools_row = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("surface_tools"))
        .expect("surface tools record");
    let (_, _, instructions) = tool_copy("delegate");
    assert_eq!(
        initialize["response"]["result"]["instructions"].as_str(),
        instructions.as_deref(),
        "MCP server instructions mismatch"
    );
    let tools = tools_row["response"]["result"]["tools"]
        .as_array()
        .expect("tools array");
    assert_eq!(tools.len(), 3, "delegation surface tool count mismatch");
    let mut seen = Vec::new();
    for tool in tools {
        let name = tool["name"].as_str().expect("tool name");
        seen.push(name.to_owned());
        let (_, description, _) = tool_copy(name);
        assert_eq!(
            tool["description"].as_str(),
            Some(description.as_str()),
            "tool description mismatch for {name}"
        );
        let schema = &tool["inputSchema"];
        if let Err(error) = jsonschema::draft202012::meta::validate(schema) {
            panic!("schema for {name} is not valid draft 2020-12: {error}");
        }
    }
    seen.sort();
    assert_eq!(
        seen,
        vec!["cancel_subagent", "delegate", "resolve_subagent_review"]
    );
    let review_schema = tools
        .iter()
        .find(|tool| tool["name"].as_str() == Some("resolve_subagent_review"))
        .and_then(|tool| tool["inputSchema"]["properties"]["response"].as_object())
        .expect("review response schema");
    let review_schema = Value::Object(review_schema.clone());
    let validator = jsonschema::draft202012::new(&review_schema).expect("review schema validator");
    for valid in [
        json!({"decision":"allow_once"}),
        json!({"decision":"deny"}),
        json!({"decision":"escalate"}),
        json!({"decision":"cancel"}),
        json!({"decision":"answer","content":{"text":"answer"}}),
    ] {
        assert!(
            validator.is_valid(&valid),
            "valid review response rejected: {valid}"
        );
    }
    for invalid in [
        json!({"decision":"allow_once","extra":true}),
        json!({"decision":"allow_once","content":null}),
        json!({"decision":"answer","content":"not-an-object"}),
        json!({"decision":"answer"}),
        json!({"decision":"bogus"}),
    ] {
        assert!(
            !validator.is_valid(&invalid),
            "invalid review response accepted: {invalid}"
        );
    }
    let delegate_schema = tools
        .iter()
        .find(|tool| tool["name"].as_str() == Some("delegate"))
        .map(|tool| &tool["inputSchema"])
        .expect("delegate schema");
    assert_eq!(
        delegate_schema["anyOf"],
        json!([{"required":["task"]},{"required":["tasks"]}])
    );
    assert_eq!(delegate_schema["additionalProperties"], json!(false));
    assert_eq!(delegate_schema["properties"]["tasks"]["maxItems"], json!(8));
}

pub fn simple_join_worker(gate: &std::path::Path) -> acpc_e2e::fake_acp_spec::PromptScript {
    acpc_e2e::fake_acp_spec::PromptScript {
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
                cost: Some(acpc_e2e::fake_acp_spec::CostSpec {
                    amount: 2.0,
                    currency: "USD".into(),
                }),
            },
            Step::Finish { stop_reason: None },
        ],
    }
}
