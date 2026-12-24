use super::support::*;

pub fn assert_delegation_trace(logs_dir: &Path, verbose_log: &Path) {
    let bearer = Regex::new(r"(?i)bearer\s+[0-9a-z._=+/\-]{8,}").expect("bearer pattern");
    let verbose = fs::read_to_string(verbose_log).expect("verbose log");
    assert!(
        !bearer.is_match(&verbose),
        "verbose log contains an unredacted bearer token"
    );
    let rows = acpc_e2e::acpc_world::parse_jsonl(&verbose);
    for (component, event) in [
        ("mcp_bridge", "server_started"),
        ("mcp_bridge", "initialize"),
        ("mcp_bridge", "tool_call"),
        ("orchestration", "subagent_invoke"),
        ("orchestration", "worker_spawned"),
        ("orchestration", "worker_finished"),
    ] {
        assert!(
            rows.iter()
                .any(|row| row["component"] == component && row["event"] == event),
            "missing diagnostic event {component}/{event}"
        );
    }
    let mut redacted_http_init = false;
    let mut traced_connections = 0;
    for entry in fs::read_dir(logs_dir).expect("logs directory") {
        let path = entry.expect("log entry").path();
        if !path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("acp-wire-") && name.ends_with(".jsonl"))
        {
            continue;
        }
        let trace = fs::read_to_string(path).expect("wire trace");
        assert!(
            !bearer.is_match(&trace),
            "wire trace contains an unredacted bearer token"
        );
        let frames = acpc_e2e::acpc_world::parse_jsonl(&trace);
        if frames.iter().any(|row| {
            row["session_id"] == "mock-session"
                && row["direction"] == "out"
                && row["frame"]["method"] == "session/prompt"
        }) {
            traced_connections += 1;
        }
        redacted_http_init |= frames.iter().any(|row| {
            row["direction"] == "out"
                && row["frame"]["method"] == "session/new"
                && row["frame"]["params"]["mcpServers"]
                    .as_array()
                    .is_some_and(|servers| {
                        servers.iter().any(|server| {
                            server["type"] == "http"
                                && server["headers"].as_array().is_some_and(|headers| {
                                    headers.iter().any(|header| {
                                        header["name"] == "Authorization"
                                            && header["value"] == "Bearer [redacted]"
                                    })
                                })
                        })
                    })
        });
    }
    assert!(
        redacted_http_init,
        "missing HTTP session/new frame with a redacted authorization header"
    );
    assert!(
        traced_connections >= 2,
        "distinct connections sharing the same native session ID must retain separate traces"
    );
}

fn http_batch_lead_prompts(gate: &Path, beta_ready: &Path) -> Vec<PromptScript> {
    vec![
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
                validation_request("unknown_operation", &json!({}), "validation_unknown_tool"),
                validation_request("delegate", &json!({}), "validation_delegate_neither"),
                validation_request(
                    "delegate",
                    &json!({"task":"alpha task","tasks":[{"task":"beta task"}]}),
                    "validation_delegate_both",
                ),
                validation_request(
                    "delegate",
                    &json!({"tasks":[]}),
                    "validation_delegate_empty_tasks",
                ),
                validation_request(
                    "delegate",
                    &json!({"task":"  "}),
                    "validation_delegate_empty_task",
                ),
                validation_request(
                    "delegate",
                    &json!({"task":"alpha task","label":"bad\nlabel"}),
                    "validation_delegate_control_label",
                ),
                validation_request(
                    "delegate",
                    &json!({"label":"alpha","tasks":[{"task":"beta task"}]}),
                    "validation_delegate_label_with_tasks",
                ),
                validation_request(
                    "delegate",
                    &json!({"task":"alpha task","unexpected":true}),
                    "validation_delegate_unknown_key",
                ),
                validation_request(
                    "delegate",
                    &json!({"task":"x".repeat(16 * 1024 + 1)}),
                    "validation_delegate_oversized_task",
                ),
                validation_request(
                    "delegate",
                    &json!({"tasks":(0..9).map(|index| json!({"task":format!("task {index}")})).collect::<Vec<_>>()}),
                    "validation_delegate_too_many",
                ),
                validation_request(
                    "resolve_subagent_review",
                    &json!({"ticket":"nonexistent-ticket","response":{"decision":"allow_once","content":null}}),
                    "validation_review_shape",
                ),
                validation_request("cancel_subagent", &json!({}), "validation_cancel_missing"),
                validation_request(
                    "cancel_subagent",
                    &json!({"handle":"  "}),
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
                Step::WaitFile {
                    path: beta_ready.display().to_string(),
                    timeout_ms: Some(5_000),
                },
                Step::McpCall(McpCallStep {
                    tool: "cancel_subagent".into(),
                    arguments: json!({"handle":"{{var:beta_handle}}"}),
                    record_as: Some("cancel".into()),
                    ..McpCallStep::default()
                }),
                Step::McpCall(McpCallStep {
                    tool: "cancel_subagent".into(),
                    arguments: json!({"handle":"{{var:beta_handle}}"}),
                    record_as: Some("cancel_again".into()),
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
    ]
}

fn join_payload(lead_rows: &[Value]) -> &Value {
    let join = lead_rows
        .iter()
        .find(|row| row["kind"].as_str() == Some("join"))
        .expect("join record");
    &join["payload"]
}

fn assert_join_payload(payload: &Value) {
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
}

fn assert_delegate_labels(lead_rows: &[Value]) -> String {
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
    delegated["delegated"][1]["handle"]
        .as_str()
        .expect("beta handle")
        .to_owned()
}

fn assert_cancel_records(lead_rows: &[Value], beta: &str) {
    for (kind, status, terminal_state) in [
        ("cancel", CancelSubagentStatus::Cancelled, None),
        (
            "cancel_again",
            CancelSubagentStatus::AlreadyFinished,
            Some(AssignmentLifecycle::Cancelled),
        ),
    ] {
        let record = lead_rows
            .iter()
            .find(|row| row["kind"] == kind)
            .expect("cancellation response");
        assert_eq!(record["is_error"], false, "{record}");
        assert!(record["rpc_error"].is_null(), "{record}");
        let result: CancelSubagentOutput =
            serde_json::from_str(record["text"].as_str().expect("cancel text"))
                .expect("cancel output JSON");
        assert_eq!(result.handle, beta);
        assert_eq!(result.label, "beta");
        assert_eq!(result.status, status);
        assert_eq!(result.already_finished, kind == "cancel_again");
        assert_eq!(result.terminal_state, terminal_state);
    }
    let outcomes = join_payload(lead_rows)["outcomes"]
        .as_array()
        .expect("outcomes array");
    assert_eq!(
        outcomes.iter().filter(|row| row["handle"] == beta).count(),
        1
    );
}

fn assert_beta_reap(worker_rows: &[Value], beta_ready: &Path) {
    assert_eq!(
        fs::read_to_string(beta_ready).expect("beta started"),
        "prompt received"
    );
    let worker = worker_rows
        .iter()
        .find(|row| row["kind"] == "prompt" && row["text"] == "beta task")
        .expect("beta received its prompt before cancellation");
    let pid = u32::try_from(worker["pid"].as_u64().expect("beta pid")).expect("PID fits u32");
    assert!(
        !acpc_e2e::process_alive(pid),
        "cancelled beta was not reaped"
    );
}

fn assert_validation_records(lead_rows: &[Value]) {
    assert_mcp_surface(lead_rows);
    assert_rpc_validation(
        lead_rows,
        "validation_unknown_tool",
        "Unknown tool: unknown_operation",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_neither",
        "provide 'task' and/or 'resume_handle' for one assignment, or 'tasks' (non-empty array), without mixing single-assignment keys into a batch",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_both",
        "single-assignment keys are only valid without 'tasks'",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_empty_tasks",
        "provide 'task' and/or 'resume_handle'",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_empty_task",
        "task must be a non-empty string",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_control_label",
        "control characters",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_label_with_tasks",
        "single-assignment keys are only valid without 'tasks'",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_unknown_key",
        "unknown argument(s): unexpected",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_oversized_task",
        "16384-byte limit",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_delegate_too_many",
        "at most 8 assignments",
    );
    assert_rpc_validation(lead_rows, "validation_review_shape", "review response");
    assert_rpc_validation(
        lead_rows,
        "validation_cancel_missing",
        "missing required key 'handle'",
    );
    assert_rpc_validation(
        lead_rows,
        "validation_cancel_blank",
        "non-empty text without control characters",
    );
    assert_tool_error(lead_rows, "cancel_unknown", "unknown child handle");
    assert_tool_error(lead_rows, "resolve_unknown", "not pending");
}

fn assert_prompt_hygiene(lead_rows: &[Value], worker_rows: &[Value]) {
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
    let lead_prompt = new["system_text"].as_str().expect("lead system prompt");
    assert!(
        lead_prompt.contains("acpc-subagents MCP delegation tools"),
        "system prompt lacks delegation instructions: {new}"
    );
    assert!(
        !lead_prompt.contains("{{"),
        "unrendered delegation placeholder: {lead_prompt}"
    );
    assert!(
        lead_prompt.len() <= 840,
        "MCP lead prompt exceeds the 840-byte budget: {} bytes",
        lead_prompt.len()
    );
    assert!(
        !lead_prompt.contains("fixture-downstream"),
        "worker harness leaked into lead system prompt"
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
}

#[tokio::test]
async fn mcp_http_batch_cancel_join_and_projection() {
    let world = AcpcWorld::new();
    let gate = world.workspace.join("worker-gate");
    let beta_ready = world.path("worker-started-beta task");
    let (mut lead, lead_log, lead_records) =
        orchestration_scenario(&world, "lead", FakeVersion::V2, true);
    lead.prompts = http_batch_lead_prompts(&gate, &beta_ready);
    let (mut worker, worker_log, worker_records) =
        orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    let mut hold = simple_join_worker(&gate);
    hold.steps.insert(
        0,
        Step::WriteFile {
            path: world.path("worker-started-{{task}}").display().to_string(),
            content: "prompt received".into(),
        },
    );
    worker.prompts = vec![hold];
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("fixture-downstream", &worker, false);
    let verbose_log = world.path("orchestration-verbose.jsonl");
    let completed = world
        .prompt_extra(
            "lead",
            "root task",
            &[
                "--worker",
                "fixture-downstream",
                "--allow-automated-workers",
                "--trace-acp",
                "--log-file",
                verbose_log.to_str().expect("UTF-8 log path"),
            ],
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
    assert_delegation_trace(&world.data_dir.join("logs"), &verbose_log);
    let lead_rows = read_jsonl(&lead_records);
    let worker_rows = read_jsonl(&worker_records);
    let payload = join_payload(&lead_rows);
    assert_join_payload(payload);
    let beta = assert_delegate_labels(&lead_rows);
    assert_cancel_records(&lead_rows, &beta);
    assert_beta_reap(&worker_rows, &beta_ready);
    assert_validation_records(&lead_rows);
    assert_prompt_hygiene(&lead_rows, &worker_rows);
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
