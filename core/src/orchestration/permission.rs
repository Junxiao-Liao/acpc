use acpc_protocol::negotiation::Version;
use serde_json::{Value, json};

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
            && is_delegation_mcp_tool_call(tool_call, params)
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
        Some("tool_call") => embedded_tool_call(subject)
            .map(PermissionSubject::ToolCall)
            .unwrap_or(PermissionSubject::Other),
        Some("command") => subject
            .get("command")
            .and_then(Value::as_str)
            .map(PermissionSubject::Command)
            .unwrap_or(PermissionSubject::Other),
        _ => embedded_tool_call(subject)
            .or_else(|| params.get("toolCall"))
            .map(PermissionSubject::ToolCall)
            .unwrap_or(PermissionSubject::Other),
    }
}

pub(crate) fn targets_builtin_subagent_server(value: &Value) -> bool {
    scan_for_builtin_server(value, 0)
}

fn scan_for_builtin_server(value: &Value, depth: usize) -> bool {
    if depth > 6 {
        return false;
    }
    match value {
        Value::String(text) => {
            let normalized = normalize_server_name(text);
            normalized.contains("acpc-subagents")
        }
        Value::Array(items) => items
            .iter()
            .any(|item| scan_for_builtin_server(item, depth + 1)),
        Value::Object(map) => map
            .values()
            .any(|inner| scan_for_builtin_server(inner, depth + 1)),
        _ => false,
    }
}

fn get_ci<'a>(object: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let map = object.as_object()?;
    for (key, value) in map {
        if keys.iter().any(|wanted| key.eq_ignore_ascii_case(wanted)) {
            return Some(value);
        }
    }
    None
}

pub(crate) fn normalize_server_name(name: &str) -> String {
    name.to_ascii_lowercase().replace('_', "-")
}

pub(crate) fn is_builtin_subagent_server(name: &str) -> bool {
    normalize_server_name(name) == "acpc-subagents"
}

fn server_strings(tool_call: &Value, params: &Value) -> Vec<String> {
    let mut servers = Vec::new();
    if let Some(input) = tool_call.get("rawInput") {
        if let Some(server) =
            get_ci(input, &["server_name", "servername", "server"]).and_then(Value::as_str)
        {
            servers.push(server.to_owned());
        }
        if let Some(request) = input.get("request").and_then(Value::as_object) {
            for (key, value) in request {
                if key.to_ascii_lowercase().contains("server")
                    && key.to_ascii_lowercase().contains("name")
                    && let Some(server) = value.as_str()
                {
                    servers.push(server.to_owned());
                }
            }
            if let Some(meta) = request.get("_meta").and_then(Value::as_object) {
                for (key, value) in meta {
                    if key.to_ascii_lowercase().contains("server")
                        && let Some(server) = value.as_str()
                    {
                        servers.push(server.to_owned());
                    }
                }
            }
        }
        if let Some(meta) = input.get("_meta").and_then(Value::as_object) {
            for (key, value) in meta {
                if key.to_ascii_lowercase().contains("server")
                    && let Some(server) = value.as_str()
                {
                    servers.push(server.to_owned());
                }
            }
        }
    }
    for container in [tool_call, params] {
        if let Some(meta) = container.get("_meta").and_then(Value::as_object) {
            for (key, value) in meta {
                let lower = key.to_ascii_lowercase();
                if lower.contains("server")
                    && lower.contains("name")
                    && let Some(server) = value.as_str()
                {
                    servers.push(server.to_owned());
                }
            }
        }
    }
    servers
}

fn tool_name_strings(tool_call: &Value, params: &Value) -> Vec<String> {
    let mut names = Vec::new();
    if let Some(input) = tool_call.get("rawInput") {
        if let Some(name) =
            get_ci(input, &["tool_name", "toolname", "name"]).and_then(Value::as_str)
        {
            names.push(name.to_owned());
        }
        if let Some(request) = input.get("request") {
            if let Some(meta) = request.get("_meta").and_then(Value::as_object) {
                for (key, value) in meta {
                    let lower = key.to_ascii_lowercase();
                    if lower.contains("tool")
                        && lower.contains("name")
                        && let Some(name) = value.as_str()
                    {
                        names.push(name.to_owned());
                    }
                }
            }
            if let Some(message) = request.get("message").and_then(Value::as_str) {
                for tool in advertised_tool_names() {
                    if message.contains(&format!("tool \"{tool}\"")) {
                        names.push(tool);
                    }
                }
            }
        }
    }
    if let Some(name) = tool_call.get("name").and_then(Value::as_str) {
        names.push(name.to_owned());
    }
    if let Some(title) = tool_call.get("title").and_then(Value::as_str)
        && let Some(parsed) = title_tool_name(title)
    {
        names.push(parsed);
    }
    for container in [tool_call, params] {
        if let Some(meta) = container.get("_meta").and_then(Value::as_object) {
            for (key, value) in meta {
                let lower = key.to_ascii_lowercase();
                if (lower.contains("toolname") || lower.contains("tool_name"))
                    && let Some(name) = value.as_str()
                {
                    names.push(name.to_owned());
                }
            }
        }
    }
    names
}

fn is_delegation_mcp_tool_call(tool_call: &Value, params: &Value) -> bool {
    if server_strings(tool_call, params)
        .iter()
        .any(|server| is_builtin_subagent_server(server))
    {
        return true;
    }
    if let Some(title) = tool_call.get("title").and_then(Value::as_str) {
        let normalized = normalize_server_name(title);
        if normalized.contains("acpc-subagents") {
            return true;
        }
    }
    for name in tool_name_strings(tool_call, params) {
        if let Some((server, _tool)) = mcp_prefixed_parts(&name)
            && is_builtin_subagent_server(&server)
        {
            return true;
        }
    }
    false
}

fn mcp_prefixed_parts(name: &str) -> Option<(String, String)> {
    let stripped = name.strip_prefix("mcp__")?;
    let (server, tool) = stripped.split_once("__")?;
    if server.is_empty() || tool.is_empty() {
        return None;
    }
    Some((server.to_owned(), tool.to_owned()))
}

fn title_tool_name(title: &str) -> Option<String> {
    let trimmed = title.trim();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["mcp tool ", "tool "] {
        if lower.starts_with(prefix) {
            let candidate = trimmed[prefix.len()..]
                .split_whitespace()
                .next()
                .unwrap_or("");
            if !candidate.is_empty() {
                return Some(candidate.to_owned());
            }
        }
    }
    None
}

fn advertised_tool_names() -> Vec<String> {
    crate::orchestration::mcp_bridge::subagent_tool_definitions()
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
        .unwrap_or_default()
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

pub(crate) fn tool_command_text(tool_call: &Value) -> Option<String> {
    command_text(tool_call)
}

pub(crate) fn shell_word_list(input: &str) -> Option<Vec<String>> {
    shell_words(input)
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
