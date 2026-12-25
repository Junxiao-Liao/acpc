use crate::orchestration::shell_syntax::{has_outside_single_quotes, shell_words};
use crate::orchestration::tool_call::DELEGATION_TOOLS;
use serde_json::Value;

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

pub(super) fn server_strings(tool_call: &Value, params: &Value) -> Vec<String> {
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

pub(super) fn tool_name_strings(tool_call: &Value, params: &Value) -> Vec<String> {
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
                names.extend(
                    DELEGATION_TOOLS
                        .iter()
                        .filter(|tool| message.contains(&format!("tool \"{tool}\"")))
                        .map(|tool| (*tool).to_owned()),
                );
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

pub(super) fn is_delegation_mcp_tool_call(tool_call: &Value, params: &Value) -> bool {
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

pub(super) fn mcp_prefixed_parts(name: &str) -> Option<(String, String)> {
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

pub(super) fn is_delegation_command(actual: &str, command: &str) -> bool {
    let special = |ch: char| matches!(ch, ';' | '&' | '|' | '`' | '$' | '<' | '>' | '\n' | '\r');
    let could_run_more = if cfg!(windows) {
        actual.contains(special)
    } else {
        has_outside_single_quotes(actual, special)
    };
    if could_run_more {
        return false;
    }
    let Some(actual) = shell_words(actual) else {
        return false;
    };
    let Some(expected) = shell_words(command) else {
        return false;
    };
    let Some(actual_prefix) = actual.get(..expected.len()) else {
        return false;
    };
    if actual_prefix != expected.as_slice() {
        return false;
    }
    actual
        .get(expected.len()..)
        .is_some_and(crate::worker_process::is_worker_operation)
}
