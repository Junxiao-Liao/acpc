use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Version {
    V1,
    V2,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct Capabilities {
    pub sessions: bool,
    pub list: bool,
    pub load: bool,
    pub resume: bool,
    pub system_prompt: bool,
    pub additional_directories: bool,
    pub subagents: bool,
    pub mcp_http: bool,
    pub mcp_stdio: bool,
    pub mid_turn_steer: bool,
    pub mid_turn_prompts: bool,
    pub native_delegation_switch: bool,
}

impl Capabilities {
    pub fn supports_mcp(self) -> bool {
        self.mcp_http || self.mcp_stdio
    }

    pub fn supports_mid_turn_input(self) -> bool {
        self.mid_turn_steer || self.mid_turn_prompts
    }
}

pub struct Negotiated {
    pub version: Version,
    pub capabilities: Capabilities,
}

pub fn initialize(forms: bool) -> Value {
    let info = json!({"name":"acpc","version":env!("CARGO_PKG_VERSION")});
    let mut capabilities = serde_json::Map::new();
    let mut client_capabilities = serde_json::Map::new();
    if forms {
        capabilities.insert("elicitation".to_owned(), json!({"form":{}}));
        client_capabilities.insert("elicitation".to_owned(), json!({"form":{}}));
    }
    json!({"protocolVersion":2,"info": info,"capabilities":capabilities,"clientInfo":info,"clientCapabilities":client_capabilities})
}

pub fn negotiate(response: &Value) -> Result<Negotiated, &'static str> {
    let object = response
        .as_object()
        .ok_or("initialize response must be an object")?;
    let version = object
        .get("protocolVersion")
        .and_then(Value::as_u64)
        .ok_or("protocolVersion must be numeric")?;
    let v2_info = object.get("info").filter(|value| value.is_object());
    let legacy_info = object.get("agentInfo").filter(|value| value.is_object());
    let legacy_capabilities = object
        .get("agentCapabilities")
        .filter(|value| value.is_object());

    if version == 2 && v2_info.is_some() {
        if legacy_info.is_some() || legacy_capabilities.is_some() {
            return Err("ambiguous initialize response version");
        }
        let capabilities = object.get("capabilities").and_then(Value::as_object);
        let session = capabilities.and_then(|capabilities| capabilities.get("session"));
        let session = session.filter(|value| value.is_object());
        let mcp = capabilities
            .and_then(|capabilities| capabilities.get("mcpCapabilities"))
            .or_else(|| {
                let session = session?;
                session.get("mcpCapabilities")
            })
            .or_else(|| {
                let session = session?;
                session.get("mcp")
            });
        return Ok(Negotiated {
            version: Version::V2,
            capabilities: Capabilities {
                sessions: session.is_some(),
                list: session.is_some(),
                load: false,
                resume: session.is_some(),
                system_prompt: optional_capability(session, "systemPrompt"),
                additional_directories: optional_capability(session, "additionalDirectories"),
                subagents: optional_capability(session, "subagents"),
                mcp_http: optional_capability(mcp, "http"),
                mcp_stdio: optional_capability(mcp, "stdio"),
                mid_turn_steer: meta_flag(object, "acpc/midTurnInput"),
                mid_turn_prompts: meta_flag(object, "cognition.ai/midTurnPrompts"),
                native_delegation_switch: meta_flag(object, "acpc/nativeDelegation"),
            },
        });
    }

    if v2_info.is_none()
        && (version == 1
            || (version == 2 && (legacy_info.is_some() || legacy_capabilities.is_some())))
    {
        let agent_capabilities = object
            .get("agentCapabilities")
            .filter(|value| value.is_object());
        let mcp = agent_capabilities.and_then(|capabilities| capabilities.get("mcpCapabilities"));
        let session_capabilities = agent_capabilities
            .and_then(|capabilities| capabilities.get("sessionCapabilities"))
            .filter(|value| value.is_object());
        return Ok(Negotiated {
            version: Version::V1,
            capabilities: Capabilities {
                sessions: true,
                list: optional_capability(session_capabilities, "list"),
                load: agent_capabilities
                    .and_then(|capabilities| capabilities.get("loadSession"))
                    .is_some_and(|value| value == &Value::Bool(true)),
                resume: optional_capability(session_capabilities, "resume"),
                system_prompt: optional_capability(session_capabilities, "systemPrompt"),
                additional_directories: optional_capability(
                    session_capabilities,
                    "additionalDirectories",
                ),
                subagents: optional_capability(session_capabilities, "subagents"),
                mcp_http: mcp.and_then(|value| value.get("http")) == Some(&Value::Bool(true)),
                mcp_stdio: mcp.and_then(|value| value.get("stdio")) != Some(&Value::Bool(false)),
                mid_turn_steer: meta_flag(object, "acpc/midTurnInput"),
                mid_turn_prompts: meta_flag(object, "cognition.ai/midTurnPrompts"),
                native_delegation_switch: meta_flag(object, "acpc/nativeDelegation"),
            },
        });
    }

    Err("unrecognized initialize response version")
}

fn meta_flag(object: &serde_json::Map<String, Value>, key: &str) -> bool {
    let nested = [
        object.get("_meta"),
        object
            .get("capabilities")
            .and_then(|value| value.get("_meta")),
        object
            .get("agentCapabilities")
            .and_then(|value| value.get("_meta")),
        object
            .get("capabilities")
            .and_then(|value| value.get("session"))
            .and_then(|value| value.get("_meta")),
        object
            .get("agentCapabilities")
            .and_then(|value| value.get("sessionCapabilities"))
            .and_then(|value| value.get("_meta")),
    ];
    nested.into_iter().any(|meta| {
        meta.and_then(|meta| meta.get(key))
            .is_some_and(|value| value == &Value::Bool(true))
    })
}

fn optional_capability(parent: Option<&Value>, name: &str) -> bool {
    parent
        .and_then(|value| value.get(name))
        .is_some_and(|value| value == &Value::Bool(true) || value.is_object())
}
