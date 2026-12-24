use crate::fake_acp_spec::{McpRequestStep, Step};
use serde_json::{Value, json};

use crate::orchestration_support::prompt_file;

pub fn surface_request(method: &str, record_as: &str) -> Step {
    Step::McpRequest(McpRequestStep {
        method: method.into(),
        record_as: Some(record_as.into()),
        ..McpRequestStep::default()
    })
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
    let required_alternatives = delegate_schema["anyOf"]
        .as_array()
        .expect("delegate required alternatives");
    for required in ["task", "tasks", "resume_handle"] {
        assert!(
            required_alternatives.iter().any(|alternative| {
                alternative["required"]
                    .as_array()
                    .is_some_and(|keys| keys.iter().any(|key| key.as_str() == Some(required)))
            }),
            "delegate schema does not accept {required}"
        );
    }
    assert_eq!(delegate_schema["additionalProperties"], json!(false));
    let properties = &delegate_schema["properties"];
    assert_eq!(properties["resume_handle"]["type"], json!("string"));
    assert_eq!(properties["timeout_secs"]["type"], json!("integer"));
    assert_eq!(properties["timeout_secs"]["minimum"], json!(1));
    assert_eq!(properties["tasks"]["maxItems"], json!(8));
    let item_properties = &properties["tasks"]["items"]["properties"];
    assert_eq!(item_properties["resume_handle"]["type"], json!("string"));
    assert_eq!(item_properties["timeout_secs"]["type"], json!("integer"));
}
