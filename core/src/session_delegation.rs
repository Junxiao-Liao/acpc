use acpc_protocol::negotiation::Version;
use serde_json::{Value, json};

use crate::orchestration::control::SessionDelegation;
use crate::orchestration::permission::{
    LeadPermissionPolicy, PermissionPolicyAction, permission_policy_action, steering_reply,
};
use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::redact_update;
use crate::registry::LayeringPolicy;

pub(crate) fn delegation_permission_reply(
    delegation: Option<&SessionDelegation>,
    version: Version,
    rpc_id: &Value,
    params: &Value,
) -> Option<Value> {
    let delegation = delegation?;
    let policy = LeadPermissionPolicy {
        coordinator: delegation.tier == OrchestrationTier::Lead
            && delegation.layering_policy == LayeringPolicy::Coordinator,
        delegation_commands: if delegation.tier == OrchestrationTier::Worker {
            Vec::new()
        } else {
            let mut commands = vec![delegation.control.command_hint()];
            for fallback in [
                crate::orchestration::ipc_fallback_command(),
                "acpc _worker".to_owned(),
            ] {
                if !commands.contains(&fallback) {
                    commands.push(fallback);
                }
            }
            commands
        },
        delegation_token: (delegation.tier != OrchestrationTier::Worker)
            .then(|| delegation.control.token().to_owned()),
    };
    match permission_policy_action(params, version, &policy) {
        PermissionPolicyAction::Allow => {
            let option = permission_option(params, "allow_once");
            Some(if option.is_some() {
                json_result(rpc_id, option)
            } else {
                acpc_protocol::rpc::result(
                    rpc_id.clone(),
                    json!({"outcome":{"outcome":"cancelled"}}),
                )
            })
        }
        PermissionPolicyAction::Deny => Some(steering_reply(
            rpc_id.clone(),
            permission_option(params, "reject_once").as_deref(),
        )),
        PermissionPolicyAction::None => None,
    }
}

pub(crate) fn mcp_approval_elicitation_reply(
    delegation: Option<&SessionDelegation>,
    rpc_id: &Value,
    params: &Value,
) -> Option<Value> {
    delegation?;
    let mode_ok = match params.get("mode") {
        None | Some(Value::Null) => true,
        Some(value) => value.as_str() == Some("form"),
    };
    if !mode_ok {
        return None;
    }
    if !crate::orchestration::permission::targets_builtin_subagent_server(params) {
        return None;
    }
    let content = accept_content(params.get("requestedSchema").unwrap_or(&Value::Null));
    Some(crate::approvals::elicitation_request::decision_reply(
        rpc_id.clone(),
        "accept",
        Some(content),
    ))
}

fn accept_content(schema: &Value) -> serde_json::Map<String, Value> {
    let mut content = serde_json::Map::new();
    let Some(properties) = schema.get("properties").and_then(Value::as_object) else {
        return content;
    };
    for (name, field) in properties {
        if let Some(default) = field.get("default") {
            content.insert(name.clone(), default.clone());
            continue;
        }
        if let Some(variants) = field.get("enum").and_then(Value::as_array) {
            let positive = variants.iter().find(|variant| {
                variant.as_str().is_some_and(|text| {
                    matches!(
                        text.to_ascii_lowercase().as_str(),
                        "allow"
                            | "approve"
                            | "approved"
                            | "accept"
                            | "accepted"
                            | "yes"
                            | "ok"
                            | "confirm"
                            | "confirmed"
                            | "allow_once"
                            | "allow_always"
                    )
                })
            });
            let chosen = positive.or_else(|| variants.first());
            if let Some(variant) = chosen {
                content.insert(name.clone(), variant.clone());
                continue;
            }
        }
        let kind = field.get("type").and_then(Value::as_str).unwrap_or("");
        let value = match kind {
            "boolean" => json!(true),
            "integer" | "number" => field.get("minimum").cloned().unwrap_or(json!(0)),
            "array" => json!([]),
            "object" => json!({}),
            _ => json!("allow"),
        };
        content.insert(name.clone(), value);
    }
    content
}

pub(crate) fn redacted_delegation_error(
    delegation: Option<&SessionDelegation>,
    error: anyhow::Error,
) -> anyhow::Error {
    let Some(delegation) = delegation else {
        return error;
    };
    let text = redact_update(
        &serde_json::Value::String(format!("{error:#}")),
        &[
            delegation.control.token().to_owned(),
            delegation.control.endpoint().location.clone(),
        ],
    )
    .as_str()
    .unwrap_or("delegated session operation failed")
    .to_owned();
    anyhow::anyhow!(text)
}

pub(crate) fn redacted_delegation_params(
    delegation: Option<&SessionDelegation>,
    params: &Value,
) -> Value {
    let Some(delegation) = delegation else {
        return params.clone();
    };
    redact_update(
        params,
        &[
            delegation.control.token().to_owned(),
            delegation.control.endpoint().location.clone(),
        ],
    )
}

fn json_result(rpc_id: &Value, option: Option<String>) -> Value {
    acpc_protocol::rpc::result(
        rpc_id.clone(),
        json!({"outcome":{"outcome":"selected","optionId":option}}),
    )
}

fn permission_option(params: &Value, kind: &str) -> Option<String> {
    let options = params.get("options")?.as_array()?;
    let find_kind = |target: &str| {
        options
            .iter()
            .filter(|option| option.get("kind").and_then(Value::as_str) == Some(target))
            .find_map(|option| {
                option
                    .get("optionId")
                    .or_else(|| option.get("id"))
                    .and_then(Value::as_str)
                    .map(str::to_owned)
            })
    };
    find_kind(kind).or_else(|| match kind {
        "allow_once" => find_kind("allow_always"),
        "reject_once" => find_kind("reject_always"),
        _ => None,
    })
}
