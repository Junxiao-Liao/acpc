use acpc_protocol::negotiation::Version;
use serde_json::{Value, json};

use crate::orchestration::tool_call::{SubagentToolCall, subagent_tool_call};

#[derive(Clone, Default)]
pub struct LeadPermissionPolicy {
    pub coordinator: bool,
    pub delegation_commands: Vec<String>,
    pub delegation_token: Option<String>,
}

pub enum PermissionPolicyAction {
    Allow,
    Deny,
    None,
}

pub fn permission_policy_action(
    params: &Value,
    version: Version,
    policy: &LeadPermissionPolicy,
) -> PermissionPolicyAction {
    let subject = permission_subject(params, version);
    if let Some(token) = policy.delegation_token.as_deref() {
        if let Some(actual) = subject.command_text()
            && policy
                .delegation_commands
                .iter()
                .any(|command| is_delegation_command(&actual, command, token))
        {
            return PermissionPolicyAction::Allow;
        }
        if let PermissionSubject::ToolCall(tool_call) = subject
            && is_delegation_mcp_tool_call(tool_call)
        {
            return PermissionPolicyAction::Allow;
        }
    }
    if policy.coordinator && subject.workspace_mutating() {
        return PermissionPolicyAction::Deny;
    }
    PermissionPolicyAction::None
}

pub fn steering_reply(rpc_id: Value, option: Option<&str>) -> Value {
    let mut response = match option {
        Some(option) => json!({"outcome":{"outcome":"selected","optionId":option}}),
        None => json!({"outcome":{"outcome":"cancelled"}}),
    };
    response["_meta"] = json!({
        "reason":"Coordinator tier: delegate workspace edits to your downstream subagent."
    });
    acpc_protocol::rpc::result(rpc_id, response)
}

enum PermissionSubject<'a> {
    ToolCall(&'a Value),
    Command(&'a str),
    Other,
}

impl PermissionSubject<'_> {
    fn command_text(&self) -> Option<String> {
        match self {
            Self::ToolCall(tool_call) => command_text(tool_call),
            Self::Command(command) => Some((*command).to_owned()),
            Self::Other => None,
        }
    }

    fn workspace_mutating(&self) -> bool {
        match self {
            Self::ToolCall(tool_call) => workspace_mutating(tool_call),
            Self::Command(command) => shell_mutating(command),
            Self::Other => false,
        }
    }
}

fn permission_subject<'a>(params: &'a Value, version: Version) -> PermissionSubject<'a> {
    if version == Version::V1 {
        return params
            .get("toolCall")
            .map(PermissionSubject::ToolCall)
            .unwrap_or(PermissionSubject::Other);
    }
    let Some(subject) = params.get("subject") else {
        return params
            .get("toolCall")
            .map(PermissionSubject::ToolCall)
            .unwrap_or(PermissionSubject::Other);
    };
    match subject.get("type").and_then(Value::as_str) {
        Some("tool_call") => subject
            .get("toolCall")
            .map(PermissionSubject::ToolCall)
            .unwrap_or(PermissionSubject::Other),
        Some("command") => subject
            .get("command")
            .and_then(Value::as_str)
            .map(PermissionSubject::Command)
            .unwrap_or(PermissionSubject::Other),
        _ => params
            .get("toolCall")
            .map(PermissionSubject::ToolCall)
            .unwrap_or(PermissionSubject::Other),
    }
}

fn is_delegation_mcp_tool_call(tool_call: &Value) -> bool {
    if is_codex_delegation_mcp_tool_call(tool_call) {
        return true;
    }
    let known_tools = advertised_tool_names();
    let raw_input = tool_call.get("rawInput");
    let server_is_subagents = raw_input
        .and_then(|input| {
            input
                .get("server_name")
                .or_else(|| input.get("serverName"))
                .or_else(|| input.get("server"))
        })
        .and_then(Value::as_str)
        == Some("acpc-subagents");
    let raw_tool_name = raw_input
        .and_then(|input| {
            input
                .get("tool_name")
                .or_else(|| input.get("toolName"))
                .or_else(|| input.get("name"))
        })
        .and_then(Value::as_str)
        .or_else(|| tool_call.get("name").and_then(Value::as_str))
        .or_else(|| tool_call.get("title").and_then(Value::as_str))
        .unwrap_or("");
    let matched_tool = known_tools.iter().find(|tool| {
        raw_tool_name == tool.as_str()
            || raw_tool_name == format!("mcp__acpc-subagents__{tool}")
            || raw_tool_name == format!("acpc-subagents/{tool}")
            || raw_tool_name == format!("acpc-subagents:{tool}")
            || (server_is_subagents && raw_tool_name.contains(tool.as_str()))
    });
    let Some(tool_name) = matched_tool else {
        return false;
    };
    let explicit_server_match = server_is_subagents
        || raw_tool_name.contains("acpc-subagents")
        || tool_call
            .get("title")
            .and_then(Value::as_str)
            .is_some_and(|title| title.contains("acpc-subagents"));
    let arguments = raw_input.and_then(|input| {
        input
            .get("arguments")
            .or_else(|| input.get("tool_params"))
            .or_else(|| input.get("params"))
            .or_else(|| {
                (input.get("worker").is_some() || input.get("task").is_some()).then_some(input)
            })
    });
    if let Some(arguments) = arguments {
        let params = json!({"name": tool_name, "arguments": arguments});
        return matches!(subagent_tool_call(&params), SubagentToolCall::Valid(_));
    }
    explicit_server_match
}

fn is_codex_delegation_mcp_tool_call(tool_call: &Value) -> bool {
    let Some(input) = tool_call.get("rawInput") else {
        return false;
    };
    if input.get("server_name").and_then(Value::as_str) != Some("acpc-subagents") {
        return false;
    }
    let Some(request) = input.get("request") else {
        return false;
    };
    if request.get("mode").and_then(Value::as_str) != Some("form") {
        return false;
    }
    let Some(meta) = request.get("_meta") else {
        return false;
    };
    if meta.get("codex_approval_kind").and_then(Value::as_str) != Some("mcp_tool_call") {
        return false;
    }
    let Some(arguments) = meta.get("tool_params") else {
        return false;
    };
    let message = request.get("message").and_then(Value::as_str).unwrap_or("");
    for (name, description) in advertised_tools() {
        let titled = meta
            .get("tool_title")
            .or_else(|| meta.get("tool_name"))
            .and_then(Value::as_str)
            == Some(name.as_str());
        if !titled && !message.contains(&format!("tool \"{name}\"")) {
            continue;
        }
        if meta.get("tool_description").and_then(Value::as_str) != Some(description.as_str()) {
            continue;
        }
        let params = json!({"name":name,"arguments":arguments});
        if matches!(subagent_tool_call(&params), SubagentToolCall::Valid(_)) {
            return true;
        }
    }
    false
}

fn advertised_tools() -> Vec<(String, String)> {
    crate::orchestration::mcp_bridge::subagent_tool_definitions()
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| {
                    let name = tool.get("name").and_then(Value::as_str)?;
                    let description = tool.get("description").and_then(Value::as_str)?;
                    Some((name.to_owned(), description.to_owned()))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn advertised_tool_names() -> Vec<String> {
    advertised_tools()
        .iter()
        .map(|(name, _)| name.clone())
        .collect()
}

fn is_delegation_command(actual: &str, command: &str, token: &str) -> bool {
    if actual
        .chars()
        .any(|ch| matches!(ch, ';' | '&' | '|' | '`' | '$' | '<' | '>' | '\n' | '\r'))
    {
        return false;
    }
    let Some(actual) = shell_words(actual) else {
        return false;
    };
    let Some(expected) = shell_words(command) else {
        return false;
    };
    if actual.len() < expected.len() + 2 || actual[..expected.len()] != expected[..] {
        return false;
    }
    let action = actual[expected.len()].as_str();
    if actual[expected.len() + 1] != token {
        return false;
    }
    match action {
        "spawn" | "send" | "resolve" | "resolve_review" => actual.len() == expected.len() + 4,
        "await" | "cancel" => actual.len() == expected.len() + 3,
        "list" => actual.len() == expected.len() + 2,
        _ => false,
    }
}

fn shell_words(input: &str) -> Option<Vec<String>> {
    #[derive(PartialEq)]
    enum Quote {
        None,
        Single,
        Double,
    }
    let mut words = Vec::new();
    let mut word = String::new();
    let mut quote = Quote::None;
    let mut in_word = false;
    let mut chars = input.chars();
    while let Some(ch) = chars.next() {
        match quote {
            Quote::None if ch.is_whitespace() => {
                if in_word {
                    words.push(std::mem::take(&mut word));
                    in_word = false;
                }
            }
            Quote::None if ch == '\'' => {
                quote = Quote::Single;
                in_word = true;
            }
            Quote::None if ch == '"' => {
                quote = Quote::Double;
                in_word = true;
            }
            Quote::None if ch == '\\' => {
                word.push(chars.next()?);
                in_word = true;
            }
            Quote::Single if ch == '\'' => quote = Quote::None,
            Quote::Double if ch == '"' => quote = Quote::None,
            Quote::Double if ch == '\\' => {
                let escaped = chars.next()?;
                match escaped {
                    '"' | '\\' => word.push(escaped),
                    other => {
                        word.push('\\');
                        word.push(other);
                    }
                }
                in_word = true;
            }
            _ => {
                word.push(ch);
                in_word = true;
            }
        }
    }
    if quote != Quote::None {
        return None;
    }
    if in_word {
        words.push(word);
    }
    Some(words)
}

fn command_text(tool_call: &Value) -> Option<String> {
    let input = tool_call.get("rawInput")?;
    command_text_value(input, 0)
}

fn command_text_value(value: &Value, depth: usize) -> Option<String> {
    if depth > 5 {
        return None;
    }
    match value {
        Value::String(command) => Some(command.clone()),
        Value::Array(items) => {
            let words = items
                .iter()
                .map(Value::as_str)
                .collect::<Option<Vec<_>>>()?;
            Some(shell_join(&words))
        }
        Value::Object(map) => {
            for key in ["command", "cmd", "script", "input"] {
                if let Some(base) = map
                    .get(key)
                    .and_then(|value| command_text_value(value, depth + 1))
                {
                    let args = map
                        .get("args")
                        .or_else(|| map.get("argv"))
                        .and_then(Value::as_array)
                        .map(|items| items.iter().filter_map(Value::as_str).collect::<Vec<_>>())
                        .unwrap_or_default();
                    return if args.is_empty() {
                        Some(base)
                    } else {
                        Some(format!("{} {}", base, shell_join(&args)))
                    };
                }
            }
            map.get("args")
                .or_else(|| map.get("argv"))
                .and_then(|value| command_text_value(value, depth + 1))
        }
        _ => None,
    }
}

fn shell_join(words: &[&str]) -> String {
    words
        .iter()
        .map(|word| shell_quote_word(word))
        .collect::<Vec<_>>()
        .join(" ")
}

fn shell_quote_word(word: &str) -> String {
    if !word.is_empty()
        && word
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/' | ':'))
    {
        return word.to_owned();
    }
    format!("'{}'", word.replace('\'', "'\\''"))
}

fn workspace_mutating(tool_call: &Value) -> bool {
    let kind = tool_call
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    if matches!(
        kind.as_str(),
        "edit" | "write" | "delete" | "move" | "create" | "apply_patch" | "patch"
    ) {
        return true;
    }
    if !matches!(
        kind.as_str(),
        "execute" | "shell" | "bash" | "terminal" | "command"
    ) {
        return false;
    }
    let Some(command) = command_text(tool_call) else {
        return false;
    };
    shell_mutating(&command)
}

fn shell_mutating(command: &str) -> bool {
    let lower = command.to_ascii_lowercase();
    has_file_redirection(command)
        || lower.contains(" rm ")
        || lower.starts_with("rm ")
        || lower.contains(" mv ")
        || lower.starts_with("mv ")
        || lower.contains(" cp ")
        || lower.starts_with("cp ")
        || lower.contains(" mkdir ")
        || lower.starts_with("mkdir ")
        || lower.contains(" touch ")
        || lower.starts_with("touch ")
        || lower.contains("chmod ")
        || lower.contains("chown ")
        || lower.contains("sed -i")
        || lower.contains("perl -pi")
        || lower.contains("git add")
        || lower.contains("git commit")
        || lower.contains("git checkout")
        || lower.contains("git switch")
        || lower.contains("git restore")
        || lower.contains("git reset")
        || lower.contains("git clean")
        || lower.contains("npm install")
        || lower.contains("pnpm install")
        || lower.contains("yarn install")
        || lower.contains("cargo add")
}

fn has_file_redirection(command: &str) -> bool {
    let bytes = command.as_bytes();
    let mut index = 0usize;
    let mut in_single = false;
    let mut in_double = false;
    while index < bytes.len() {
        let byte = bytes[index];
        if byte == b'\\' && !in_single {
            index += 2;
            continue;
        }
        if byte == b'\'' && !in_double {
            in_single = !in_single;
            index += 1;
            continue;
        }
        if byte == b'"' && !in_single {
            in_double = !in_double;
            index += 1;
            continue;
        }
        if !in_single && !in_double && byte == b'>' {
            let prev = index.checked_sub(1).map(|i| bytes[i]);
            let next = bytes.get(index + 1).copied();
            if matches!(prev, Some(b'-' | b'=')) || next == Some(b'=') {
                index += 1;
                continue;
            }
            if next == Some(b'&') {
                let mut target = index + 2;
                while target < bytes.len() && bytes[target].is_ascii_whitespace() {
                    target += 1;
                }
                if target < bytes.len() && (bytes[target].is_ascii_digit() || bytes[target] == b'-')
                {
                    index = target + 1;
                    continue;
                }
            }
            let mut target = index + 1;
            if matches!(next, Some(b'>' | b'|')) {
                target += 1;
            }
            while target < bytes.len() && bytes[target].is_ascii_whitespace() {
                target += 1;
            }
            let rest = &command[target..];
            let token = rest
                .split(|ch: char| ch.is_ascii_whitespace() || matches!(ch, ';' | '&' | '|' | ')'))
                .next()
                .unwrap_or("");
            if token == "/dev/null" || token == "nul" || token == "NUL" {
                index = target + token.len();
                continue;
            }
            return true;
        }
        index += 1;
    }
    false
}
