use std::path::PathBuf;

use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    ExtractPromptStep, FakeVersion, HttpHeaderSpec, McpCallStep, McpHttpProbeStep, McpRequestStep,
    PromptScript, Scenario, Step, VarExtraction,
};
use serde_json::{Value, json};

fn role_paths(world: &AcpcWorld, role: &str) -> (PathBuf, PathBuf, PathBuf) {
    (
        world.path(&format!("{role}.log")),
        world.path(&format!("{role}.jsonl")),
        world.path(&format!("{role}.pid")),
    )
}

fn orchestration_scenario(
    world: &AcpcWorld,
    role: &str,
    version: FakeVersion,
    delegates: bool,
) -> (Scenario, PathBuf, PathBuf) {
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
    scenario.capabilities.mcp_http = delegates;
    scenario.capabilities.mcp_stdio = delegates;
    scenario.validate_turn_serial = true;
    (scenario, log, records)
}

fn read_jsonl(path: &PathBuf) -> Vec<Value> {
    std::fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("fixture record json"))
        .collect()
}

fn assert_logs_clean(paths: &[PathBuf]) {
    for path in paths {
        let text = std::fs::read_to_string(path).unwrap_or_default();
        assert!(text.is_empty(), "fixture violation in {path:?}: {text}");
    }
}

fn validation_request(tool: &str, arguments: Value, record_as: &str) -> Step {
    Step::McpRequest(McpRequestStep {
        method: "tools/call".into(),
        params: json!({"name": tool, "arguments": arguments}),
        record_as: Some(record_as.into()),
        expect_error: true,
        ..McpRequestStep::default()
    })
}

fn surface_request(method: &str, record_as: &str) -> Step {
    Step::McpRequest(McpRequestStep {
        method: method.into(),
        record_as: Some(record_as.into()),
        ..McpRequestStep::default()
    })
}

fn prompt_file(path: &str) -> String {
    std::fs::read_to_string(acpc_e2e::workspace_root().join("core/prompts").join(path))
        .expect("prompt file")
}

fn tool_copy(name: &str) -> (String, String, Option<String>) {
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

fn assert_mcp_surface(lead_rows: &[Value]) {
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

fn assert_rpc_validation(lead_rows: &[Value], kind: &str, needle: &str) {
    let row = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("validation record {kind} missing"));
    let response = &row["response"];
    assert_eq!(
        response["error"]["code"].as_i64(),
        Some(-32602),
        "validation {kind} RPC code mismatch: {response}"
    );
    let message = response["error"]["message"].as_str().unwrap_or_default();
    assert!(
        message.contains(needle),
        "validation {kind} message missing {needle:?}: {message}"
    );
}

fn assert_tool_error(lead_rows: &[Value], kind: &str, needle: &str) {
    let row = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some(kind))
        .unwrap_or_else(|| panic!("tool error record {kind} missing"));
    assert_eq!(
        row["is_error"].as_bool(),
        Some(true),
        "{kind} was not a tool error"
    );
    let text = row["text"].as_str().unwrap_or_default();
    assert!(
        text.contains(needle),
        "{kind} text missing {needle:?}: {text}"
    );
}

#[tokio::test]
async fn mcp_http_batch_cancel_join_and_projection() {
    let world = AcpcWorld::new();
    let gate = world.workspace.join("worker-gate");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = vec![
        PromptScript {
            expect_text: Some("root task".into()),
            ack: None,
            steps: vec![
                Step::McpHttpProbe(McpHttpProbeStep {
                    headers: vec![HttpHeaderSpec {
                        name: "authorization".into(),
                        value: "Bearer wrong".into(),
                    }],
                    body: Some(r#"{"jsonrpc":"2.0","id":"bad","method":"ping"}"#.into()),
                    use_config_auth: false,
                    expect_status: 401,
                    record_as: Some("http_unauthorized".into()),
                    ..McpHttpProbeStep::default()
                }),
                Step::McpHttpProbe(McpHttpProbeStep {
                    headers: vec![HttpHeaderSpec {
                        name: "accept".into(),
                        value: "text/plain".into(),
                    }],
                    body: Some("{}".into()),
                    expect_status: 406,
                    ..McpHttpProbeStep::default()
                }),
                Step::McpHttpProbe(McpHttpProbeStep {
                    headers: vec![HttpHeaderSpec {
                        name: "mcp-protocol-version".into(),
                        value: "1999-01-01".into(),
                    }],
                    body: Some("{}".into()),
                    expect_status: 400,
                    ..McpHttpProbeStep::default()
                }),
                Step::McpHttpProbe(McpHttpProbeStep {
                    path: "/.well-known/oauth-protected-resource/mcp".into(),
                    body: Some("{}".into()),
                    expect_status: 404,
                    ..McpHttpProbeStep::default()
                }),
                Step::McpHttpProbe(McpHttpProbeStep {
                    method: "GET".into(),
                    body: None,
                    expect_status: 405,
                    ..McpHttpProbeStep::default()
                }),
                Step::McpHttpProbe(McpHttpProbeStep {
                    content_type: false,
                    body: Some("{}".into()),
                    expect_status: 415,
                    ..McpHttpProbeStep::default()
                }),
                surface_request("initialize", "surface_initialize"),
                surface_request("tools/list", "surface_tools"),
                validation_request("unknown_operation", json!({}), "validation_unknown_tool"),
                validation_request("delegate", json!({}), "validation_delegate_neither"),
                validation_request(
                    "delegate",
                    json!({"task":"alpha task","tasks":[{"task":"beta task"}]}),
                    "validation_delegate_both",
                ),
                validation_request(
                    "delegate",
                    json!({"tasks":[]}),
                    "validation_delegate_empty_tasks",
                ),
                validation_request(
                    "delegate",
                    json!({"task":"  "}),
                    "validation_delegate_empty_task",
                ),
                validation_request(
                    "delegate",
                    json!({"task":"alpha task","label":"bad\nlabel"}),
                    "validation_delegate_control_label",
                ),
                validation_request(
                    "delegate",
                    json!({"label":"alpha","tasks":[{"task":"beta task"}]}),
                    "validation_delegate_label_with_tasks",
                ),
                validation_request(
                    "delegate",
                    json!({"task":"alpha task","unexpected":true}),
                    "validation_delegate_unknown_key",
                ),
                validation_request(
                    "delegate",
                    json!({"task":"x".repeat(16 * 1024 + 1)}),
                    "validation_delegate_oversized_task",
                ),
                validation_request(
                    "delegate",
                    json!({"tasks":(0..9).map(|index| json!({"task":format!("task {index}")})).collect::<Vec<_>>()}),
                    "validation_delegate_too_many",
                ),
                validation_request(
                    "resolve_subagent_review",
                    json!({"ticket":"nonexistent-ticket","response":{"decision":"allow_once","content":null}}),
                    "validation_review_shape",
                ),
                validation_request("cancel_subagent", json!({}), "validation_cancel_missing"),
                validation_request(
                    "cancel_subagent",
                    json!({"handle":"  "}),
                    "validation_cancel_blank",
                ),
                Step::McpCall(McpCallStep {
                    tool: "cancel_subagent".into(),
                    arguments: json!({"handle":"unknown-handle"}),
                    record_as: Some("cancel_unknown".into()),
                    expect_error: true,
                    ..McpCallStep::default()
                }),
                Step::McpCall(McpCallStep {
                    tool: "resolve_subagent_review".into(),
                    arguments: json!({"ticket":"nonexistent-ticket","response":{"decision":"allow_once"}}),
                    record_as: Some("resolve_unknown".into()),
                    expect_error: true,
                    ..McpCallStep::default()
                }),
                Step::McpCall(McpCallStep {
                    tool: "delegate".into(),
                    arguments: json!({"tasks":[
                        {"label":" ALPHA__ ","task":"alpha task"},
                        {"label":"beta","task":"beta task"},
                        {"task":"gamma task"}
                    ]}),
                    extract: vec![
                        VarExtraction {
                            pointer: "/delegated/0/handle".into(),
                            save_as: "alpha_handle".into(),
                        },
                        VarExtraction {
                            pointer: "/delegated/1/handle".into(),
                            save_as: "beta_handle".into(),
                        },
                    ],
                    record_as: Some("delegate".into()),
                    ..McpCallStep::default()
                }),
                Step::McpCall(McpCallStep {
                    tool: "cancel_subagent".into(),
                    arguments: json!({"handle":"{{var:beta_handle}}"}),
                    record_as: Some("cancel".into()),
                    ..McpCallStep::default()
                }),
                Step::WriteFile {
                    path: gate.display().to_string(),
                    content: "release".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
        PromptScript {
            expect_text: None,
            ack: None,
            steps: vec![
                Step::ExtractPrompt(ExtractPromptStep {
                    pointer: "/".into(),
                    save_as: "join_payload".into(),
                }),
                Step::Record {
                    kind: "join".into(),
                    data: json!({"payload":"{{var:join_payload}}"}),
                },
                Step::Text {
                    text: "final plain answer".into(),
                },
                Step::Finish { stop_reason: None },
            ],
        },
    ];
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    worker.prompts = vec![PromptScript {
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
    }];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "root task",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(
        completed.success(),
        "orchestration failed: stderr={}\nlead-log={}\nworker-log={}",
        completed.stderr,
        std::fs::read_to_string(&lead_log).unwrap_or_default(),
        std::fs::read_to_string(&worker_log).unwrap_or_default()
    );
    assert_eq!(completed.stdout, "final plain answer");
    assert_logs_clean(&[lead_log, worker_log]);
    let lead_rows = read_jsonl(&lead_records);
    let worker_rows = read_jsonl(&worker_records);
    let join = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("join"))
        .expect("join record");
    let payload = &join["payload"];
    let outcomes = payload["outcomes"].as_array().expect("outcomes array");
    assert_eq!(outcomes.len(), 3, "join outcomes mismatch: {payload}");
    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["label"].as_str() == Some("alpha")
                && outcome["status"].as_str() == Some("done")
                && outcome["report"].as_str() == Some("alpha task answer")),
        "alpha outcome missing: {payload}"
    );
    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["label"].as_str() == Some("beta")
                && outcome["status"].as_str() == Some("cancelled")),
        "beta cancellation missing: {payload}"
    );
    assert_eq!(
        payload["complete"].as_bool(),
        Some(true),
        "join payload incomplete: {payload}"
    );

    assert!(
        outcomes
            .iter()
            .any(|outcome| outcome["label"].as_str() == Some("worker-3")
                && outcome["status"].as_str() == Some("done")
                && outcome["report"].as_str() == Some("gamma task answer")),
        "gamma outcome missing: {payload}"
    );
    let delegate = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("delegate"))
        .expect("delegate record");
    let delegated: Value = serde_json::from_str(delegate["text"].as_str().unwrap_or_default())
        .expect("delegate output json");
    let labels: Vec<&str> = delegated["delegated"]
        .as_array()
        .expect("delegated array")
        .iter()
        .filter_map(|item| item["label"].as_str())
        .collect();
    assert_eq!(labels, vec!["alpha", "beta", "worker-3"]);
    assert_mcp_surface(&lead_rows);
    assert_rpc_validation(
        &lead_rows,
        "validation_unknown_tool",
        "Unknown tool: unknown_operation",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_neither",
        "provide either 'task' (single) or 'tasks' (non-empty array), not both",
    );
    assert_rpc_validation(&lead_rows, "validation_delegate_both", "provide either");
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_empty_tasks",
        "provide either",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_empty_task",
        "task must be a non-empty string",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_control_label",
        "control characters",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_label_with_tasks",
        "label is only valid with 'task'",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_unknown_key",
        "unknown argument(s): unexpected",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_oversized_task",
        "16384-byte limit",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_delegate_too_many",
        "at most 8 assignments",
    );
    assert_rpc_validation(&lead_rows, "validation_review_shape", "review response");
    assert_rpc_validation(
        &lead_rows,
        "validation_cancel_missing",
        "missing required key 'handle'",
    );
    assert_rpc_validation(
        &lead_rows,
        "validation_cancel_blank",
        "non-empty text without control characters",
    );
    assert_tool_error(&lead_rows, "cancel_unknown", "unknown child handle");
    assert_tool_error(&lead_rows, "resolve_unknown", "not pending");
    let new = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("session_new"))
        .expect("lead session_new record");
    let servers = new["mcp_servers"].as_array().expect("mcp servers");
    assert_eq!(servers.len(), 1, "lead server config mismatch: {new}");
    assert_eq!(servers[0]["type"].as_str(), Some("http"));
    assert_eq!(servers[0]["has_url"].as_bool(), Some(true));
    assert_eq!(
        servers[0]["header_names"],
        json!(["Authorization"]),
        "HTTP authorization shape mismatch"
    );
    assert!(
        new["system_text"]
            .as_str()
            .unwrap_or_default()
            .contains("acpc-subagents MCP delegation tools"),
        "system prompt lacks delegation instructions: {new}"
    );
    let prompts: Vec<&Value> = lead_rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("prompt"))
        .collect();
    assert_eq!(
        prompts.len(),
        2,
        "lead prompt count mismatch: {lead_rows:?}"
    );
    assert_eq!(prompts[0]["text"].as_str(), Some("root task"));
    assert!(
        !prompts[0]["text"]
            .as_str()
            .unwrap_or_default()
            .contains("delegation_instructions"),
        "system-prompt lead user turn was not clean"
    );
    let worker_news: Vec<&Value> = worker_rows
        .iter()
        .filter(|row| row["kind"].as_str() == Some("session_new"))
        .collect();
    assert_eq!(worker_news.len(), 3, "worker session count mismatch");
    for row in worker_news {
        assert_eq!(row["mcp_servers"].as_array().map(Vec::len), Some(0));
        assert!(
            row["system_text"]
                .as_str()
                .unwrap_or_default()
                .contains("bounded worker"),
            "worker system prompt missing: {row}"
        );
    }
    let session_id = completed.session_id().expect("session id");
    let events = world.replay_events(&session_id, None).await;
    let serialized = serde_json::to_string(&events).unwrap_or_default();
    assert!(
        serialized.contains("subagent_update"),
        "subagent projections missing: {serialized}"
    );
    assert!(
        serialized.contains("\"stopReason\":\"cancelled\""),
        "cancelled projection missing: {serialized}"
    );
    assert!(
        serialized.contains("session_message"),
        "report routing projection missing: {serialized}"
    );
}
