use super::{
    ACTIVE_TOOL_LIMIT, HandoffError, HandoffFacts, HandoffTouchedFile, HandoffVerification,
    OPEN_ERROR_LIMIT, TOUCHED_FILE_LIMIT, ToolCallState, VERIFICATION_LIMIT, Value, clean_limit,
    compact_text, exit_code, push_bounded_item,
};
use acpc_protocol::tool_call::readable_arguments;

impl HandoffFacts {
    pub(super) fn apply_tool_update(&mut self, update: &Value, origin: Option<&str>) {
        if !matches!(
            update.get("sessionUpdate").and_then(Value::as_str),
            Some("tool_call" | "tool_call_update")
        ) {
            return;
        }
        let key = tool_call_key(update);
        let mut state = key
            .as_deref()
            .and_then(|key| self.active_tools.remove(key))
            .unwrap_or_default();
        state.merge(update);
        if state.paths.len() > 8 {
            state.paths.truncate(8);
        }
        self.record_touched_files(&state, origin);
        let status = update
            .get("status")
            .and_then(Value::as_str)
            .unwrap_or("running")
            .to_owned();
        let terminal = matches!(
            status.as_str(),
            "completed" | "done" | "ok" | "failed" | "error" | "cancelled"
        );
        if matches!(status.as_str(), "failed" | "error") {
            let detail = error_text(update).unwrap_or_else(|| "failed".to_owned());
            self.push_error(HandoffError {
                source: state.title.clone().unwrap_or_else(|| "tool".to_owned()),
                kind: state.kind.clone(),
                paths: state.paths.clone(),
                error: detail,
                origin: origin.map(str::to_owned),
            });
        }
        if terminal && is_verification_tool(&state) {
            self.push_verification(HandoffVerification {
                tool: state.title.clone().unwrap_or_else(|| "tool".to_owned()),
                status: status.clone(),
                target: state.target.clone(),
                detail: if matches!(status.as_str(), "failed" | "error") {
                    error_text(update)
                } else {
                    None
                },
                exit_code: exit_code(update),
            });
        }
        if !terminal && let Some(key) = key {
            if self.active_tools.len() >= ACTIVE_TOOL_LIMIT
                && let Some(oldest) = self.active_tools.keys().next().cloned()
            {
                self.active_tools.remove(&oldest);
            }
            self.active_tools.insert(key, state);
        }
    }

    fn record_touched_files(&mut self, state: &ToolCallState, origin: Option<&str>) {
        if state.paths.is_empty() {
            return;
        }
        let action = tool_action(state);
        for path in &state.paths {
            if self.touched_files.iter().any(|file| {
                file.path == *path && file.action == action && file.origin.as_deref() == origin
            }) {
                continue;
            }
            push_bounded_item(
                &mut self.touched_files,
                TOUCHED_FILE_LIMIT,
                HandoffTouchedFile {
                    path: path.clone(),
                    action: action.to_owned(),
                    origin: origin.map(str::to_owned),
                },
            );
        }
    }

    pub(super) fn push_error(&mut self, error: HandoffError) {
        if error.error.trim().is_empty() {
            return;
        }
        if let Some(existing) = self.open_errors.iter_mut().find(|existing| {
            existing.source == error.source
                && existing.error == error.error
                && existing.origin == error.origin
        }) {
            if existing.kind.is_none() {
                existing.kind = error.kind;
            }
            for path in error.paths {
                if !existing.paths.contains(&path) {
                    existing.paths.push(path);
                }
            }
            return;
        }
        push_bounded_item(&mut self.open_errors, OPEN_ERROR_LIMIT, error);
    }

    fn push_verification(&mut self, verification: HandoffVerification) {
        if self.verification.iter().any(|existing| {
            existing.tool == verification.tool
                && existing.status == verification.status
                && existing.target == verification.target
                && existing.detail == verification.detail
                && existing.exit_code == verification.exit_code
        }) {
            return;
        }
        push_bounded_item(&mut self.verification, VERIFICATION_LIMIT, verification);
    }
}

impl ToolCallState {
    fn merge(&mut self, update: &Value) {
        if let Some(title) = update
            .get("title")
            .and_then(Value::as_str)
            .or_else(|| update.get("name").and_then(Value::as_str))
            .filter(|title| !title.trim().is_empty())
        {
            self.title = Some(clean_limit(title, 400));
        }
        if let Some(kind) = update
            .get("kind")
            .and_then(Value::as_str)
            .filter(|kind| !kind.trim().is_empty())
        {
            self.kind = Some(kind.to_owned());
        }
        for path in extract_paths(update) {
            if !self.paths.contains(&path) {
                self.paths.push(path);
            }
        }
        if self.target.is_none() {
            self.target = extract_target(update);
        }
    }
}

fn tool_call_key(update: &Value) -> Option<String> {
    update
        .get("toolCallId")
        .or_else(|| update.get("tool_call_id"))
        .or_else(|| update.get("id"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
}

fn extract_paths(update: &Value) -> Vec<String> {
    let mut paths = Vec::new();
    if let Some(locations) = update.get("locations").and_then(Value::as_array) {
        for location in locations {
            let path = location
                .get("path")
                .and_then(Value::as_str)
                .or_else(|| location.get("uri").and_then(Value::as_str));
            if let Some(path) = path {
                push_path(&mut paths, path);
            }
        }
    }
    if let Some(content) = update.get("content").and_then(Value::as_array) {
        for item in content {
            scan_path_value(item, &mut paths, 0);
        }
    }
    for key in ["rawInput", "input"] {
        if let Some(input) = update.get(key) {
            scan_path_value(&readable_arguments(input), &mut paths, 0);
        }
    }
    paths
}

fn scan_path_value(value: &Value, paths: &mut Vec<String>, depth: u8) {
    if depth > 4 {
        return;
    }
    if let Some(items) = value.as_array() {
        for item in items {
            scan_path_value(item, paths, depth + 1);
        }
        return;
    }
    let Some(object) = value.as_object() else {
        return;
    };
    for (key, nested) in object {
        if is_path_key(key) {
            collect_path_value(nested, paths, depth + 1);
        } else {
            scan_path_value(nested, paths, depth + 1);
        }
    }
}

fn collect_path_value(value: &Value, paths: &mut Vec<String>, depth: u8) {
    if depth > 4 {
        return;
    }
    if let Some(path) = value.as_str() {
        push_path(paths, path);
        return;
    }
    if let Some(items) = value.as_array() {
        for item in items {
            collect_path_value(item, paths, depth + 1);
        }
        return;
    }
    scan_path_value(value, paths, depth);
}

fn is_path_key(key: &str) -> bool {
    matches!(
        key,
        "path" | "paths" | "file_path" | "filePath" | "file" | "files" | "filename" | "target_file"
    )
}

fn push_path(paths: &mut Vec<String>, path: &str) {
    let path = path.strip_prefix("file://").unwrap_or(path);
    let path = clean_limit(path, 1_000);
    if !path.is_empty() && !paths.contains(&path) {
        paths.push(path);
    }
}

fn extract_target(update: &Value) -> Option<String> {
    let input = update.get("rawInput").or_else(|| update.get("input"))?;
    let input = readable_arguments(input);
    for key in ["command", "cmd", "script"] {
        if let Some(command) = input.get(key).and_then(Value::as_str) {
            let command = compact_text(command, 1_000);
            if !command.is_empty() {
                return Some(command);
            }
        }
    }
    None
}

fn tool_action(state: &ToolCallState) -> &'static str {
    let kind = state
        .kind
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let title = state
        .title
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if kind.contains("create") || title.contains("create") {
        "created"
    } else if kind.contains("edit") || kind.contains("write") || title.contains("write") {
        "edited"
    } else if kind.contains("delete") || title.contains("delete") {
        "deleted"
    } else if kind.contains("move") || title.contains("move") {
        "moved"
    } else if kind.contains("execute") || kind.contains("command") {
        "executed"
    } else if kind.contains("search") || title.contains("search") {
        "searched"
    } else if kind.contains("fetch") || title.contains("fetch") {
        "fetched"
    } else {
        "read"
    }
}

fn is_verification_tool(state: &ToolCallState) -> bool {
    let kind = state
        .kind
        .as_deref()
        .unwrap_or_default()
        .to_ascii_lowercase();
    let text = format!(
        "{} {}",
        state.title.as_deref().unwrap_or_default(),
        state.target.as_deref().unwrap_or_default()
    )
    .to_ascii_lowercase();
    let marker = [
        "test",
        "build",
        "check",
        "lint",
        "clippy",
        "fmt",
        "format",
        "verify",
        "typecheck",
        "tsc",
        "pytest",
        "playwright",
        "nextest",
    ]
    .iter()
    .any(|needle| text.contains(needle));
    kind.contains("execute") && marker
}

fn error_text(update: &Value) -> Option<String> {
    let keys = ["error", "message", "stderr", "output", "text", "details"];
    for field in ["rawOutput", "error", "content", "message", "details"] {
        if let Some(value) = update.get(field)
            && let Some(text) = keyed_text(value, &keys, 0)
        {
            let text = compact_text(&text, 1_000);
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

fn keyed_text(value: &Value, keys: &[&str], depth: u8) -> Option<String> {
    if depth > 4 {
        return None;
    }
    if let Some(text) = value.as_str() {
        return Some(text.to_owned());
    }
    if let Some(items) = value.as_array() {
        for item in items {
            if let Some(text) = keyed_text(item, keys, depth + 1) {
                return Some(text);
            }
        }
        return None;
    }
    let object = value.as_object()?;
    for key in keys {
        let Some(nested) = object.get(*key) else {
            continue;
        };
        if let Some(text) = nested.as_str()
            && !text.trim().is_empty()
        {
            return Some(text.to_owned());
        }
        if let Some(text) = keyed_text(nested, keys, depth + 1) {
            return Some(text);
        }
    }
    None
}
