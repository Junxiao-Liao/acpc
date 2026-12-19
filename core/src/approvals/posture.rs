use crate::approvals::permission_request::SessionGrantKey;

pub const CIRCUIT_BREAKER_DENIAL_LIMIT: usize = 20;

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
                                "denied: write target '{path}' escapes the workspace root; only writes inside the workspace are granted in this headless run"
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
            "denied: workspace writes are not granted in this headless run (operator did not pass --allow-write); do not retry the same write".to_owned()
        } else if matches!(grant_key, Some(SessionGrantKey::CommandPrefix { .. })) {
            "denied: this command matches no --allow-exec rule in this headless run; do not retry the same command".to_owned()
        } else {
            "denied: outside the granted scope of this headless run; do not retry the same action"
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
