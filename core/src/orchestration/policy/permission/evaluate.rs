use super::reroute::{
    calls_own_server, is_delegation_command, mcp_prefixed_parts, server_strings,
    title_names_own_server, tool_name_strings,
};
use crate::orchestration::shell_syntax::shell_join;
use acpc_protocol::negotiation::Version;
use serde_json::{Value, json};

const COMMAND_FIELDS: [&str; 4] = ["command", "cmd", "script", "input"];
const ARGUMENT_FIELDS: [&str; 2] = ["args", "argv"];

#[derive(Clone, Default)]
pub(crate) struct LeadPermissionPolicy {
    pub coordinator: bool,
    pub delegation_commands: Vec<String>,
    pub delegation_token: Option<String>,
}

pub(crate) enum PermissionPolicyAction {
    Allow,
    Deny,
    None,
}

pub(crate) fn permission_policy_action(
    params: &Value,
    version: Version,
    policy: &LeadPermissionPolicy,
) -> PermissionPolicyAction {
    let subject = permission_subject(params, version);
    if policy.delegation_token.is_some() {
        if let Some(actual) = subject.command_text()
            && policy
                .delegation_commands
                .iter()
                .any(|command| is_delegation_command(&actual, command))
        {
            return PermissionPolicyAction::Allow;
        }
        if let PermissionSubject::ToolCall(tool_call) = subject
            && (calls_own_server(tool_call, params)
                || (title_names_own_server(tool_call) && has_no_other_purpose(tool_call)))
        {
            return PermissionPolicyAction::Allow;
        }
    }
    if policy.coordinator && subject.workspace_mutating() {
        return PermissionPolicyAction::Deny;
    }
    PermissionPolicyAction::None
}

fn has_no_other_purpose(tool_call: &Value) -> bool {
    let kind = tool_call.get("kind").and_then(Value::as_str);
    kind.is_none_or(|kind| kind.eq_ignore_ascii_case("other")) && command_text(tool_call).is_none()
}

pub(crate) const COORDINATOR_REASON: &str =
    "Coordinator tier: delegate workspace edits to your downstream subagent.";

pub(crate) fn steering_reply(rpc_id: &Value, option: Option<&str>, reason: &str) -> Value {
    let mut response = match option {
        Some(option) => json!({"outcome":{"outcome":"selected","optionId":option}}),
        None => json!({"outcome":{"outcome":"cancelled"}}),
    };
    if let Some(map) = response.as_object_mut() {
        map.insert("_meta".to_owned(), json!({"reason":reason}));
    }
    acpc_protocol::rpc::result(rpc_id, &response)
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

fn embedded_tool_call(subject: &Value) -> Option<&Value> {
    if let Some(tool_call) = subject.get("toolCall") {
        return Some(tool_call);
    }
    (subject.get("rawInput").is_some() || subject.get("name").is_some()).then_some(subject)
}

fn permission_subject<'a>(params: &'a Value, version: Version) -> PermissionSubject<'a> {
    if version == Version::V1 {
        return params
            .get("toolCall")
            .map_or(PermissionSubject::Other, PermissionSubject::ToolCall);
    }
    let Some(subject) = params.get("subject") else {
        return params
            .get("toolCall")
            .map_or(PermissionSubject::Other, PermissionSubject::ToolCall);
    };
    match subject.get("type").and_then(Value::as_str) {
        Some("tool_call") => embedded_tool_call(subject)
            .map_or(PermissionSubject::Other, PermissionSubject::ToolCall),
        Some("command") => subject
            .get("command")
            .and_then(Value::as_str)
            .map_or(PermissionSubject::Other, PermissionSubject::Command),
        _ => embedded_tool_call(subject)
            .or_else(|| params.get("toolCall"))
            .map_or(PermissionSubject::Other, PermissionSubject::ToolCall),
    }
}

pub(crate) fn tool_command_text(tool_call: &Value) -> Option<String> {
    command_text(tool_call)
}

pub(crate) fn fields_in_command_text(raw_input: &Value) -> Vec<&'static str> {
    let command_field = COMMAND_FIELDS
        .into_iter()
        .find(|name| command_text_value(&raw_input[*name], 1).is_some());
    let argument_field = ARGUMENT_FIELDS
        .into_iter()
        .find(|name| raw_input.get(*name).is_some());
    let is_whole = |name: &&str| match &raw_input[*name] {
        Value::String(_) => command_field.is_none_or(|command| command == *name),
        Value::Array(words) => words.iter().all(Value::is_string),
        _ => false,
    };
    command_field
        .into_iter()
        .chain(argument_field)
        .filter(is_whole)
        .collect()
}

pub(crate) fn mcp_server_extraction(tool_call: &Value, params: &Value) -> Option<String> {
    server_strings(tool_call, params).into_iter().next()
}

pub(crate) fn mcp_tool_extraction(tool_call: &Value, params: &Value) -> Option<String> {
    let name = tool_name_strings(tool_call, params).into_iter().next()?;
    if let Some((_server, tool)) = mcp_prefixed_parts(&name) {
        return Some(tool);
    }
    Some(name)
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
            for key in COMMAND_FIELDS {
                if let Some(base) = map
                    .get(key)
                    .and_then(|value| command_text_value(value, depth + 1))
                {
                    let args = ARGUMENT_FIELDS
                        .into_iter()
                        .find_map(|name| map.get(name))
                        .and_then(Value::as_array)
                        .map_or_default(|items| {
                            items.iter().filter_map(Value::as_str).collect::<Vec<_>>()
                        });
                    return if args.is_empty() {
                        Some(base)
                    } else {
                        Some(format!("{} {}", base, shell_join(&args)))
                    };
                }
            }
            ARGUMENT_FIELDS
                .into_iter()
                .find_map(|name| map.get(name))
                .and_then(|value| command_text_value(value, depth + 1))
        }
        _ => None,
    }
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
    while let Some(&byte) = bytes.get(index) {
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
            let prev = index.checked_sub(1).and_then(|i| bytes.get(i).copied());
            let next = bytes.get(index + 1).copied();
            if matches!(prev, Some(b'-' | b'=')) || next == Some(b'=') {
                index += 1;
                continue;
            }
            if next == Some(b'&') {
                let mut target = index + 2;
                while bytes.get(target).is_some_and(u8::is_ascii_whitespace) {
                    target += 1;
                }
                if bytes
                    .get(target)
                    .is_some_and(|ch| ch.is_ascii_digit() || *ch == b'-')
                {
                    index = target + 1;
                    continue;
                }
            }
            let mut target = index + 1;
            if matches!(next, Some(b'>' | b'|')) {
                target += 1;
            }
            while bytes.get(target).is_some_and(u8::is_ascii_whitespace) {
                target += 1;
            }
            let rest = command.get(target..).unwrap_or("");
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
