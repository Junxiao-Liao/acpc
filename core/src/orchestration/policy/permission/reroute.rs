use crate::orchestration::shell_syntax::shell_words;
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

fn advertised_tool_names() -> Vec<String> {
    crate::orchestration::mcp_bridge::subagent_tool_definitions()
        .ok()
        .as_ref()
        .and_then(Value::as_array)
        .map_or_default(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool.get("name").and_then(Value::as_str).map(str::to_owned))
                .collect()
        })
}

pub(super) fn is_delegation_command(actual: &str, command: &str) -> bool {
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
    let Some(actual_prefix) = actual.get(..expected.len()) else {
        return false;
    };
    if actual_prefix != expected.as_slice() {
        return false;
    }
    let Some((action, args)) = actual
        .get(expected.len()..)
        .and_then(|rest| rest.split_first())
    else {
        return false;
    };
    let action = action.as_str();
    fn positional_args(args: &[String], stdin_allowed: bool) -> Option<(usize, bool)> {
        let mut positional = 0usize;
        let mut stdin = false;
        for arg in args {
            match arg.as_str() {
                "--stdin" if stdin_allowed && !stdin => stdin = true,
                other if other.starts_with("--") => return None,
                _ => positional += 1,
            }
        }
        Some((positional, stdin))
    }
    match action {
        "delegate" => {
            let mut index = 0;
            let mut label = false;
            let mut task = false;
            let mut tasks_json = false;
            let mut stdin = false;
            let mut positional = 0usize;
            while let Some(arg) = args.get(index) {
                match arg.as_str() {
                    "--label" if !label && index + 1 < args.len() => {
                        label = true;
                        index += 2;
                    }
                    "--task" if !task && index + 1 < args.len() => {
                        task = true;
                        index += 2;
                    }
                    "--tasks-json" if !tasks_json && index + 1 < args.len() => {
                        tasks_json = true;
                        index += 2;
                    }
                    "--stdin" if !stdin => {
                        stdin = true;
                        index += 1;
                    }
                    other if other.starts_with("--") => return false,
                    _ => {
                        positional += 1;
                        index += 1;
                    }
                }
            }
            let inputs = usize::from(task)
                + usize::from(tasks_json)
                + usize::from(stdin)
                + usize::from(positional > 0);
            inputs == 1
                && (!stdin || !task && !tasks_json && positional == 0)
                && (!tasks_json || !label)
                && (task || tasks_json || stdin || positional > 0)
        }
        "cancel" => {
            let Some((positional, stdin)) = positional_args(args, false) else {
                return false;
            };
            !stdin && positional == 1
        }
        "resolve_review" | "resolve-review" => {
            let Some((positional, stdin)) = positional_args(args, true) else {
                return false;
            };
            positional == if stdin { 1 } else { 2 }
        }
        _ => false,
    }
}

