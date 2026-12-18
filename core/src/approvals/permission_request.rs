use acpc_protocol::approvals::PermissionCard;
use acpc_protocol::negotiation::Version;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use uuid::Uuid;

pub(super) struct PermissionRequest {
    pub rpc_id: Value,
    pub card: PermissionCard,
    pub allow_once: Option<String>,
    pub reject_once: Option<String>,
    pub exact_action: Option<[u8; 32]>,
    pub workspace_edit: bool,
}

pub(super) fn parse_request(
    rpc_id: Value,
    params: &Value,
    version: Version,
) -> Option<PermissionRequest> {
    let (tool_call, raw_title) = match version {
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
    };
    let title: String = raw_title
        .unwrap_or_default()
        .chars()
        .filter(|character| !character.is_control())
        .take(200)
        .collect();
    let title = if title.trim().is_empty() {
        "Permission requested".to_owned()
    } else {
        title
    };
    let options = params.get("options")?.as_array()?;
    if options.len() > 32 {
        return None;
    }
    let mut ids = Vec::new();
    let mut allow_once = None;
    let mut allow_fallback = None;
    let mut reject_once = None;
    let mut reject_fallback = None;
    for option in options {
        let option = option.as_object()?;
        let id = option
            .get("optionId")
            .or_else(|| option.get("id"))
            .and_then(Value::as_str)?;
        if id.is_empty() || id.len() > 256 || ids.contains(&id) {
            return None;
        }
        ids.push(id);
        match option.get("kind").and_then(Value::as_str).unwrap_or("") {
            "allow_once" if allow_once.is_none() => allow_once = Some(id.to_owned()),
            "allow_always" if allow_fallback.is_none() => allow_fallback = Some(id.to_owned()),
            "reject_once" if reject_once.is_none() => reject_once = Some(id.to_owned()),
            "reject_always" if reject_fallback.is_none() => reject_fallback = Some(id.to_owned()),
            _ => {}
        }
    }
    let allow_once = allow_once.or(allow_fallback);
    let reject_once = reject_once.or(reject_fallback);
    let mut exact_action = exact_action(tool_call);
    if exact_action.is_none() && version == Version::V2 {
        exact_action = params
            .get("subject")
            .filter(|subject| subject.get("type").and_then(Value::as_str) == Some("command"))
            .and_then(exact_command_action);
    }
    let workspace_edit = is_workspace_edit(tool_call);
    Some(PermissionRequest {
        rpc_id,
        card: PermissionCard {
            decision_id: Uuid::new_v4(),
            title,
            can_approve: allow_once.is_some(),
            can_deny: reject_once.is_some(),
            can_always_this_session: allow_once.is_some() && exact_action.is_some(),
            origin: None,
        },
        allow_once,
        reject_once,
        exact_action,
        workspace_edit,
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

fn exact_action(tool_call: Option<&serde_json::Map<String, Value>>) -> Option<[u8; 32]> {
    let tool_call = tool_call?;
    let kind = tool_call.get("kind")?.as_str()?;
    let title = tool_call.get("title")?.as_str()?;
    if kind.is_empty() || title.is_empty() {
        return None;
    }
    let mut raw_input = tool_call.get("rawInput")?.clone();
    if raw_input.as_object()?.is_empty() {
        return None;
    }
    raw_input.sort_all_objects();
    let mut locations = tool_call.get("locations").cloned().unwrap_or(Value::Null);
    locations.sort_all_objects();
    let mut key = json!({"kind":kind,"title":title,"rawInput":raw_input,"locations":locations});
    key.sort_all_objects();
    let bytes = serde_json::to_vec(&key).ok()?;
    (bytes.len() <= 16 * 1024).then(|| Sha256::digest(&bytes).into())
}

fn exact_command_action(subject: &Value) -> Option<[u8; 32]> {
    let command = subject.get("command")?.as_str()?;
    let cwd = subject.get("cwd")?.as_str()?;
    if command.is_empty() || cwd.is_empty() {
        return None;
    }
    let key = json!({"type":"command","command":command,"cwd":cwd});
    let bytes = serde_json::to_vec(&key).ok()?;
    (bytes.len() <= 16 * 1024).then(|| Sha256::digest(&bytes).into())
}

pub(crate) fn reply(rpc_id: Value, option: Option<&str>) -> Value {
    let outcome = match option {
        Some(option) => json!({"outcome":{"outcome":"selected","optionId":option}}),
        None => json!({"outcome":{"outcome":"cancelled"}}),
    };
    acpc_protocol::rpc::result(rpc_id, outcome)
}
