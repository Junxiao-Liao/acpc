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
