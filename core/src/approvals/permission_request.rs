use std::collections::{HashMap, HashSet};

use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::negotiation::Version;
use rust_i18n::t;
use serde_json::{Value, json};
use uuid::Uuid;

use super::approval_content::{always_applies_to, approval_content, approval_title};
use super::strings::PERMISSION_REQUESTED;
use super::web_request::{WebRequest, web_request};

#[derive(Clone, PartialEq, Eq, Hash)]
pub(crate) enum SessionGrantKey {
    McpTool {
        server: String,
        tool: String,
    },
    CommandPrefix {
        executable: String,
        subcommand: Option<String>,
    },
    ToolKind {
        kind: String,
        tool_name: String,
    },
    PublicWebPages,
}

pub(super) struct PermissionRequest {
    pub rpc_id: Value,
    pub card: PermissionCard,
    pub allow_once: Option<String>,
    pub allow_always: Option<String>,
    pub reject_once: Option<String>,
    pub grant_key: Option<SessionGrantKey>,
    pub workspace_edit: bool,
    pub write_paths: Vec<String>,
    pub web: Option<WebRequest>,
}

impl PermissionRequest {
    pub(super) fn offer_web_for_research(&mut self) {
        if self.web == Some(WebRequest::Public) && self.card.can_approve {
            self.card.can_always_this_session = true;
            self.card.web_for_research = true;
            self.card.always_applies_to = None;
            self.grant_key = Some(SessionGrantKey::PublicWebPages);
            self.allow_always = self
                .allow_always
                .take()
                .filter(|_| self.allow_once.is_none());
        }
    }
}

fn grant_key_for(
    tool_call: Option<&serde_json::Map<String, Value>>,
    params: &Value,
    version: Version,
) -> Option<SessionGrantKey> {
    let tool_call_value = tool_call.map(|map| Value::Object(map.clone()));
    if let Some(tool_call) = tool_call_value.as_ref() {
        if let Some(server) =
            crate::orchestration::permission::mcp_server_extraction(tool_call, params)
            && let Some(tool) =
                crate::orchestration::permission::mcp_tool_extraction(tool_call, params)
        {
            return Some(SessionGrantKey::McpTool {
                server: server.to_ascii_lowercase(),
                tool,
            });
        }
        let kind = tool_call
            .get("kind")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_ascii_lowercase();
        if matches!(
            kind.as_str(),
            "execute" | "shell" | "bash" | "terminal" | "command"
        ) && let Some(command) = crate::orchestration::permission::tool_command_text(tool_call)
        {
            return command_grant_key(&command);
        }
        let name = tool_call
            .get("name")
            .and_then(Value::as_str)
            .or_else(|| tool_call.get("title").and_then(Value::as_str))
            .unwrap_or("");
        if !kind.is_empty() && !name.is_empty() {
            return Some(SessionGrantKey::ToolKind {
                kind,
                tool_name: name.to_owned(),
            });
        }
    }
    if version == Version::V2 {
        let subject = params.get("subject");
        if let Some(subject) = subject
            && subject.get("type").and_then(Value::as_str) == Some("command")
            && let Some(command) = subject.get("command").and_then(Value::as_str)
        {
            return command_grant_key(command);
        }
    }
    None
}

fn command_grant_key(command: &str) -> Option<SessionGrantKey> {
    if crate::orchestration::permission::shell_has_operators(command) {
        return None;
    }
    let words = crate::orchestration::permission::shell_word_list(command)?;
    let executable = words.first()?.clone();
    if executable.is_empty() {
        return None;
    }
    let base = executable.rsplit('/').next().unwrap_or(&executable);
    if matches!(
        base,
        "sh" | "bash" | "zsh" | "dash" | "fish" | "cmd" | "powershell" | "pwsh"
    ) && words.get(1).is_some_and(|flag| flag.starts_with('-'))
    {
        return None;
    }
    let subcommand = words
        .get(1)
        .filter(|word| !word.starts_with('-'))
        .filter(|word| {
            word.chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.'))
        })
        .cloned();
    Some(SessionGrantKey::CommandPrefix {
        executable,
        subcommand,
    })
}

fn request_subject(
    params: &Value,
    version: Version,
) -> (Option<&serde_json::Map<String, Value>>, Option<&str>) {
    match version {
        Version::V1 => {
            let tool_call = params.get("toolCall").and_then(Value::as_object);
            let raw_title = tool_call
                .and_then(|call| call.get("title"))
                .and_then(Value::as_str)
                .or_else(|| params.get("title").and_then(Value::as_str));
            (tool_call, raw_title)
        }
        Version::V2 => {
            let subject = params.get("subject");
            let tool_call = subject
                .filter(|subject| subject.get("type").and_then(Value::as_str) == Some("tool_call"))
                .and_then(|subject| subject.get("toolCall"))
                .and_then(Value::as_object);
            let raw_title = params
                .get("title")
                .and_then(Value::as_str)
                .or_else(|| {
                    params
                        .get("toolCall")
                        .and_then(|tool_call| tool_call.get("title"))
                        .and_then(Value::as_str)
                })
                .or_else(|| {
                    subject
                        .and_then(|subject| subject.get("toolCall"))
                        .and_then(|tool_call| tool_call.get("title"))
                        .and_then(Value::as_str)
                });
            let tool_call = tool_call.or_else(|| params.get("toolCall").and_then(Value::as_object));
            (tool_call, raw_title)
        }
    }
}

struct ParsedOptions {
    allow_once: Option<String>,
    allow_always: Option<String>,
    allow_always_name: Option<String>,
    reject_once: Option<String>,
}

fn parse_options(params: &Value) -> Option<ParsedOptions> {
    let options = params
        .get("options")?
        .as_array()?
        .iter()
        .filter_map(named_option)
        .collect::<Vec<_>>();
    let kinds_by_id = options.iter().fold(
        HashMap::<&str, HashSet<&str>>::new(),
        |mut kinds, option| {
            kinds.entry(option.id).or_default().insert(option.kind);
            kinds
        },
    );
    let has_one_kind = |id: &str| kinds_by_id.get(id).is_some_and(|kinds| kinds.len() == 1);
    let first_of = |kind: &str| {
        options
            .iter()
            .find(|option| option.kind == kind && has_one_kind(option.id))
    };
    let id_of = |kind: &str| first_of(kind).map(|option| option.id.to_owned());
    let parsed = ParsedOptions {
        allow_once: id_of("allow_once"),
        allow_always: id_of("allow_always"),
        allow_always_name: first_of("allow_always")
            .and_then(|option| option.name)
            .map(ToOwned::to_owned),
        reject_once: id_of("reject_once").or_else(|| id_of("reject_always")),
    };
    let answerable = [
        &parsed.allow_once,
        &parsed.allow_always,
        &parsed.reject_once,
    ]
    .into_iter()
    .any(Option::is_some);
    answerable.then_some(parsed)
}

struct NamedOption<'a> {
    id: &'a str,
    kind: &'a str,
    name: Option<&'a str>,
}

fn named_option(option: &Value) -> Option<NamedOption<'_>> {
    let text = |key: &str| option.get(key).and_then(Value::as_str);
    let id = text("optionId").or_else(|| text("id"))?;
    (!id.is_empty()).then(|| NamedOption {
        id,
        kind: text("kind").unwrap_or_default(),
        name: text("name"),
    })
}

fn shown_title(raw_title: &str) -> String {
    Some(approval_title(raw_title))
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| t!(PERMISSION_REQUESTED).to_string())
}

pub(crate) fn requested_title(params: &Value, version: Version) -> String {
    let (_, raw_title) = request_subject(params, version);
    shown_title(raw_title.unwrap_or_default())
}

pub(super) fn parse_request(
    rpc_id: Value,
    params: &Value,
    version: Version,
) -> Option<PermissionRequest> {
    let (tool_call, raw_title) = request_subject(params, version);
    let raw_title = raw_title.unwrap_or_default();
    let title = shown_title(raw_title);
    let ParsedOptions {
        allow_once,
        allow_always,
        allow_always_name,
        reject_once,
    } = parse_options(params)?;
    let grant_key = grant_key_for(tool_call, params, version);
    let workspace_edit = is_workspace_edit(tool_call);
    let tool_call_value = tool_call.map(|map| Value::Object(map.clone()));
    let content = approval_content(params, tool_call_value.as_ref(), version, raw_title);
    let write_paths = if workspace_edit {
        crate::approvals::posture::write_path_strings(tool_call_value.as_ref())
    } else {
        Vec::new()
    };
    let approvable = allow_once.is_some() || allow_always.is_some();
    Some(PermissionRequest {
        rpc_id,
        card: PermissionCard {
            decision_id: Uuid::new_v4(),
            title,
            can_approve: approvable,
            can_deny: reject_once.is_some(),
            can_always_this_session: approvable && grant_key.is_some(),
            web_for_research: false,
            origin: None,
            content,
            always_applies_to: grant_key
                .as_ref()
                .filter(|_| approvable)
                .and_then(|grant| always_applies_to(grant, allow_always_name.as_deref())),
        },
        allow_once,
        allow_always,
        reject_once,
        grant_key,
        workspace_edit,
        write_paths,
        web: web_request(tool_call),
    })
}

fn is_workspace_edit(tool_call: Option<&serde_json::Map<String, Value>>) -> bool {
    let Some(kind) = tool_call
        .and_then(|call| call.get("kind"))
        .and_then(Value::as_str)
    else {
        return false;
    };
    matches!(
        kind.to_ascii_lowercase().as_str(),
        "edit" | "write" | "create" | "patch" | "apply_patch"
    )
}

pub(crate) fn allow_once_option(params: &Value) -> Option<String> {
    parse_options(params)?.allow_once
}

pub(crate) fn reject_option(params: &Value) -> Option<String> {
    parse_options(params)?.reject_once
}

pub(crate) fn reply(rpc_id: &Value, option: Option<&str>) -> Value {
    let outcome = match option {
        Some(option) => json!({"outcome":{"outcome":"selected","optionId":option}}),
        None => json!({"outcome":{"outcome":"cancelled"}}),
    };
    acpc_protocol::rpc::result(rpc_id, &outcome)
}
