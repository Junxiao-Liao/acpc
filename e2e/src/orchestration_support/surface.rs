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
    assert_surface_tools(tools);
    assert_review_response_schema(tools);
    assert_cancel_schema(tools);
    assert_delegate_schema(tools);
}

fn assert_surface_tools(tools: &[Value]) {
    assert_eq!(tools.len(), 4, "delegation surface tool count mismatch");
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
        assert!(
            !description.contains("finished"),
            "tool {name} description should use 'ended' instead of 'finished': {description}"
        );
        let schema = &tool["inputSchema"];
        if let Err(error) = jsonschema::draft202012::meta::validate(schema) {
            panic!("schema for {name} is not valid draft 2020-12: {error}");
        }
    }
    seen.sort();
    assert_eq!(
        seen,
        vec![
            "cancel_subagent",
            "delegate",
            "message_subagent",
            "resolve_subagent_review",
        ]
    );
}

fn assert_no_one_of_or_const(value: &Value, path: &str) {
    match value {
        Value::Object(map) => {
            assert!(
                !map.contains_key("oneOf"),
                "schema at {path} must not use oneOf: {value}"
            );
            assert!(
                !map.contains_key("const"),
                "schema at {path} must not use const: {value}"
            );
            for (key, child) in map {
                assert_no_one_of_or_const(child, &format!("{path}.{key}"));
            }
        }
        Value::Array(items) => {
            for (index, child) in items.iter().enumerate() {
                assert_no_one_of_or_const(child, &format!("{path}[{index}]"));
            }
        }
        _ => {}
    }
}

fn assert_review_response_schema(tools: &[Value]) {
    let review_schema = tools
        .iter()
        .find(|tool| tool["name"].as_str() == Some("resolve_subagent_review"))
        .and_then(|tool| tool["inputSchema"]["properties"]["response"].as_object())
        .expect("review response schema");
    let review_schema = Value::Object(review_schema.clone());
    assert_no_one_of_or_const(&review_schema, "resolve_subagent_review.response");
    assert_eq!(review_schema["required"], json!(["decision"]));
    assert_eq!(review_schema["additionalProperties"], json!(false));
    assert_eq!(
        review_schema["properties"]["decision"]["enum"],
        json!(["answer", "allow_once", "deny", "escalate", "cancel"])
    );
    assert_eq!(
        review_schema["properties"]["content"]["description"].as_str(),
        Some(
            "Object matching ticket schema. Required when decision is \"answer\"; omit otherwise."
        )
    );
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
        json!({}),
        json!({"decision":"allow_once","extra":true}),
        json!({"decision":"answer","content":"not-an-object"}),
        json!({"decision":"bogus"}),
    ] {
        assert!(
            !validator.is_valid(&invalid),
            "invalid review response accepted: {invalid}"
        );
    }
}

fn assert_cancel_schema(tools: &[Value]) {
    let cancel_schema = tools
        .iter()
        .find(|tool| tool["name"].as_str() == Some("cancel_subagent"))
        .map(|tool| &tool["inputSchema"])
        .expect("cancel_subagent schema");
    assert_eq!(
        cancel_schema["properties"]["handle"]["maxLength"],
        json!(128),
        "cancel_subagent handle must cap maxLength at 128: {cancel_schema}"
    );
    let validator = jsonschema::draft202012::new(cancel_schema).expect("cancel schema validator");
    assert!(validator.is_valid(&json!({"handle": "a".repeat(128)})));
    assert!(!validator.is_valid(&json!({"handle": "a".repeat(129)})));
}

fn assert_delegate_schema(tools: &[Value]) {
    let delegate_tool = tools
        .iter()
        .find(|tool| tool["name"].as_str() == Some("delegate"))
        .expect("delegate tool");
    let delegate_schema = &delegate_tool["inputSchema"];
    let delegate_description = delegate_tool["description"]
        .as_str()
        .expect("delegate description");
    assert!(
        delegate_description.contains("immediately without waiting"),
        "delegate description should mention async immediate return: {delegate_description}"
    );
    assert_eq!(delegate_schema["required"], json!(["tasks"]));
    assert!(delegate_schema.get("anyOf").is_none());
    assert!(delegate_schema.get("not").is_none());
    assert_eq!(delegate_schema["additionalProperties"], json!(false));
    let properties = delegate_schema["properties"]
        .as_object()
        .expect("delegate properties object");
    for legacy in [
        "label",
        "task",
        "candidate",
        "resume_handle",
        "timeout_secs",
        "allowed_tools",
        "denied_tools",
    ] {
        assert!(
            !properties.contains_key(legacy),
            "legacy top-level field '{legacy}' must not remain on delegate schema: {delegate_schema}"
        );
    }
    assert_eq!(properties["tasks"]["minItems"], json!(1));
    assert_eq!(properties["tasks"]["maxItems"], json!(64));
    let item_schema = &properties["tasks"]["items"];
    assert_eq!(item_schema["additionalProperties"], json!(false));
    assert_eq!(
        item_schema["anyOf"],
        json!([{"required":["task"]},{"required":["resume_handle"]}])
    );
    let item_properties = &item_schema["properties"];
    assert_eq!(item_properties["resume_handle"]["type"], json!("string"));
    assert_eq!(item_properties["timeout_secs"]["type"], json!("integer"));
    assert_eq!(item_properties["timeout_secs"]["minimum"], json!(0));
    let delegate_validator =
        jsonschema::draft202012::new(delegate_schema).expect("delegate schema validator");
    for valid in [
        json!({"tasks":[{"task":"do work"}]}),
        json!({"tasks":[{"resume_handle":"worker-1"}]}),
    ] {
        assert!(
            delegate_validator.is_valid(&valid),
            "valid delegate call rejected: {valid}"
        );
    }
    for invalid in [
        json!({}),
        json!({"task":"do work"}),
        json!({"tasks":[]}),
        json!({"tasks":[{"task":"do work"}],"task":"dup"}),
    ] {
        assert!(
            !delegate_validator.is_valid(&invalid),
            "invalid delegate call accepted: {invalid}"
        );
    }
}
