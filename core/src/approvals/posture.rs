use crate::approvals::permission_request::SessionGrantKey;

pub const CIRCUIT_BREAKER_DENIAL_LIMIT: usize = 20;
pub const HEADLESS_FORM_DENIED: &str = "blocked: interactive user questions are unavailable in non-interactive runs; proceed with best-effort assumptions or report the blocker";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HeadlessPosture {
    pub allow_write: bool,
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
        if spec.is_empty() {
            return None;
        }
        let (executable, subcommands) = match spec.split_once(':') {
            Some((executable, list)) => {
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
        if executable.is_empty()
            || !executable
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/'))
        {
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
    ) -> PostureDecision {
        if self.allow_all {
            return PostureDecision::Approve;
        }
        if workspace_edit && self.allow_write {
            if let Some(root) = &self.workspace_root {
                for path in write_paths {
                    if !path_within(root, path) {
                        return PostureDecision::Deny {
                            reason: format!(
                                "blocked: write target '{path}' is outside the workspace; only writes inside the workspace are permitted in this non-interactive run, so do not retry this path"
                            ),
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
        let reason = if workspace_edit {
            "blocked: workspace edits are disabled in this non-interactive run (read-only mode); do not retry edits".to_owned()
        } else if matches!(grant_key, Some(SessionGrantKey::CommandPrefix { .. })) {
            "blocked: this command is not allowlisted by --allow-exec in this non-interactive run; only explicitly granted commands are permitted, so do not retry it".to_owned()
        } else {
            "blocked: this action is outside the granted scope of this non-interactive run; do not retry it"
                .to_owned()
        };
        PostureDecision::Deny { reason }
    }
}

impl ExecGrantRule {
    pub fn matches(&self, executable: &str, subcommand: Option<&str>) -> bool {
        let base = executable.rsplit('/').next().unwrap_or(executable);
        let rule_base = self
            .executable
            .rsplit('/')
            .next()
            .unwrap_or(&self.executable);
        if executable != self.executable && base != rule_base {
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
    normalize_lexically(&absolute).starts_with(normalize_lexically(root))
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
