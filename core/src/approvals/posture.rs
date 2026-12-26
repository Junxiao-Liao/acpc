use rust_i18n::t;

use crate::approvals::permission_request::SessionGrantKey;
use crate::approvals::strings::{
    ACTION_OUTSIDE_SCOPE, COMMAND_NOT_ALLOWLISTED, HEADLESS_FORM_DENIED, WEB_ACCESS_DISABLED,
    WEB_ADDRESS_NOT_PUBLIC, WORKSPACE_EDITS_DISABLED, WRITE_TARGET_OUTSIDE_WORKSPACE,
};
use crate::approvals::web_request::WebRequest;

pub const CIRCUIT_BREAKER_DENIAL_LIMIT: usize = 20;

pub fn headless_form_denied() -> String {
    t!(HEADLESS_FORM_DENIED).to_string()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeadlessPosture {
    pub allow_write: bool,
    pub allow_web: bool,
    pub exec_rules: Vec<ExecGrantRule>,
    pub allow_all: bool,
    pub workspace_root: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExecGrantRule {
    pub executable: String,
    pub subcommands: Option<Vec<String>>,
}

pub enum PostureDecision {
    Approve,
    Deny { reason: String },
}

impl HeadlessPosture {
    pub fn parse_exec_rule(spec: &str) -> Option<ExecGrantRule> {
        let spec = spec.trim();
        let after_a_drive_letter = spec
            .get(1..)
            .is_some_and(|rest| rest.starts_with(":\\") || rest.starts_with(":/"));
        let separator = spec
            .rfind(':')
            .filter(|position| *position != 1 || !after_a_drive_letter);
        let (executable, subcommands) = match separator.and_then(|at| spec.split_at_checked(at)) {
            Some((executable, list)) => {
                let list = list.trim_start_matches(':');
                let subcommands = list
                    .split(',')
                    .map(str::trim)
                    .filter(|entry| !entry.is_empty())
                    .map(str::to_owned)
                    .collect::<Vec<_>>();
                (executable.trim(), Some(subcommands))
            }
            None => (spec, None),
        };
        let combines_commands = |ch: char| ch.is_control() || "*;&|<>`$()".contains(ch);
        let could_hold_arguments = executable.contains(' ') && !executable.contains(['/', '\\']);
        if executable.is_empty() || executable.contains(combines_commands) || could_hold_arguments {
            return None;
        }
        Some(ExecGrantRule {
            executable: executable.to_owned(),
            subcommands,
        })
    }

    pub(crate) fn decide(
        &self,
        grant_key: Option<&SessionGrantKey>,
        workspace_edit: bool,
        write_paths: &[String],
        web: Option<WebRequest>,
    ) -> PostureDecision {
        if self.allow_all {
            return PostureDecision::Approve;
        }
        if workspace_edit && self.allow_write {
            if let Some(root) = &self.workspace_root {
                for path in write_paths {
                    if !path_within(root, path) {
                        return PostureDecision::Deny {
                            reason: t!(WRITE_TARGET_OUTSIDE_WORKSPACE, path = path).to_string(),
                        };
                    }
                }
            }
            return PostureDecision::Approve;
        }
        if let Some(SessionGrantKey::CommandPrefix {
            executable,
            subcommand,
        }) = grant_key
            && self
                .exec_rules
                .iter()
                .any(|rule| rule.matches(executable, subcommand.as_deref()))
        {
            return PostureDecision::Approve;
        }
        if self.allow_web && web == Some(WebRequest::Public) {
            return PostureDecision::Approve;
        }
        let reason = if workspace_edit {
            t!(WORKSPACE_EDITS_DISABLED).to_string()
        } else if web.is_some() {
            let blocked = if self.allow_web {
                WEB_ADDRESS_NOT_PUBLIC
            } else {
                WEB_ACCESS_DISABLED
            };
            t!(blocked).to_string()
        } else if matches!(grant_key, Some(SessionGrantKey::CommandPrefix { .. })) {
            t!(COMMAND_NOT_ALLOWLISTED).to_string()
        } else {
            t!(ACTION_OUTSIDE_SCOPE).to_string()
        };
        PostureDecision::Deny { reason }
    }
}

impl ExecGrantRule {
    pub fn matches(&self, executable: &str, subcommand: Option<&str>) -> bool {
        if file_name(executable) != file_name(&self.executable) {
            return false;
        }
        match &self.subcommands {
            None => true,
            Some(allowed) => {
                let Some(actual) = subcommand else {
                    return false;
                };
                allowed.iter().any(|entry| entry == actual)
            }
        }
    }
}

fn file_name(executable: &str) -> &str {
    let name = executable.rsplit(['/', '\\']).next();
    name.unwrap_or(executable)
}

pub fn write_path_strings(tool_call: Option<&serde_json::Value>) -> Vec<String> {
    let mut paths = Vec::new();
    let mut push = |value: Option<&serde_json::Value>| {
        if let Some(text) = value.and_then(serde_json::Value::as_str)
            && !text.is_empty()
            && !paths.contains(&text.to_owned())
        {
            paths.push(text.to_owned());
        }
    };
    if let Some(tool_call) = tool_call {
        if let Some(locations) = tool_call
            .get("locations")
            .and_then(serde_json::Value::as_array)
        {
            for location in locations {
                push(location.get("path"));
            }
        }
        if let Some(input) = tool_call.get("rawInput") {
            for key in ["path", "file_path", "file", "filename", "target"] {
                push(input.get(key));
            }
        }
    }
    paths
}

fn path_within(root: &std::path::Path, target: &str) -> bool {
    let target_path = std::path::Path::new(target);
    let absolute = if target_path.is_absolute() {
        target_path.to_path_buf()
    } else {
        root.join(target_path)
    };
    let resolved_target = resolve_symlinks(&absolute);
    let resolved_root = resolve_symlinks(root);
    resolved_target.starts_with(&resolved_root)
}

fn resolve_symlinks(path: &std::path::Path) -> std::path::PathBuf {
    let mut missing = Vec::new();
    let mut cursor = path;
    loop {
        if cursor.exists() {
            let mut resolved =
                std::fs::canonicalize(cursor).unwrap_or_else(|_| cursor.to_path_buf());
            for component in missing.iter().rev() {
                resolved.push(component);
            }
            return normalize_lexically(&resolved);
        }
        match (cursor.file_name(), cursor.parent()) {
            (Some(name), Some(parent)) => {
                missing.push(name.to_os_string());
                cursor = parent;
            }
            _ => return normalize_lexically(path),
        }
    }
}

fn normalize_lexically(path: &std::path::Path) -> std::path::PathBuf {
    let mut out = std::path::PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}
