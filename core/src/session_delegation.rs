use acpc_protocol::negotiation::Version;
use acpc_protocol::orchestration::Tier;
use rust_i18n::t;
use serde_json::{Value, json};

use crate::approvals::elicitation_request::decision_reply;
use crate::orchestration::control::SessionDelegation;
use crate::orchestration::permission::{
    COORDINATOR_REASON, LeadPermissionPolicy, PermissionPolicyAction, as_request,
    mcp_server_extraction, permission_policy_action, steering_reply,
};
use crate::orchestration::redact_update;
use crate::registry::DelegationPolicy;
use crate::research::{no_edits, no_tools};
use crate::strings::session_delegation::DELEGATED_OPERATION_FAILED;

pub(crate) fn delegation_permission_reply(
    delegation: Option<&SessionDelegation>,
    version: Version,
    rpc_id: &Value,
    params: &Value,
) -> Option<Value> {
    let delegation = delegation?;
    let shared = delegation.control.shared();
    let researches = shared.research_seat().is_some();
    if shared.checks_citations() {
        let reason = no_tools().unwrap_or_else(|error| format!("{error:#}"));
        let option = permission_option(params, "reject_once");
        return Some(steering_reply(rpc_id, option.as_deref(), &reason));
    }
    let policy = permission_policy(delegation);
    match permission_policy_action(params, version, &policy) {
        PermissionPolicyAction::Allow => {
            let option = permission_option(params, "allow_once");
            Some(if option.is_some() {
                json_result(rpc_id, option.as_deref())
            } else {
                acpc_protocol::rpc::result(rpc_id, &json!({"outcome":{"outcome":"cancelled"}}))
            })
        }
        _ if let Some(reason) = shared
            .tool_limits()
            .and_then(|limits| limits.reason_to_refuse(params)) =>
        {
            Some(steering_reply(
                rpc_id,
                permission_option(params, "reject_once").as_deref(),
                &reason,
            ))
        }
        PermissionPolicyAction::Deny => {
            let reason = if researches { no_edits().ok() } else { None };
            Some(steering_reply(
                rpc_id,
                permission_option(params, "reject_once").as_deref(),
                reason.as_deref().unwrap_or(COORDINATOR_REASON),
            ))
        }
        PermissionPolicyAction::None => None,
    }
}

fn permission_policy(delegation: &SessionDelegation) -> LeadPermissionPolicy {
    let shared = delegation.control.shared();
    let has_own_tools = shared.offers_tools(delegation.tier);
    LeadPermissionPolicy {
        coordinator: shared.research_seat().is_some()
            || (delegation.tier == Tier::Lead
                && delegation.delegation_policy == DelegationPolicy::Coordinator),
        delegation_commands: if has_own_tools
            && delegation.channel == crate::orchestration::policy::DelegationChannel::Ipc
        {
            vec![delegation.control.command_hint()]
        } else {
            Vec::new()
        },
        delegation_token: has_own_tools.then(|| delegation.control.token().to_owned()),
    }
}

pub(crate) fn follow_limited_tools(delegation: Option<&SessionDelegation>, tool_call: &Value) {
    let Some(delegation) = delegation else {
        return;
    };
    let shared = delegation.control.shared();
    let Some(limits) = shared.tool_limits() else {
        return;
    };
    let own_operation = permission_policy_action(
        &as_request(tool_call),
        Version::V1,
        &permission_policy(delegation),
    );
    if !matches!(own_operation, PermissionPolicyAction::Allow) {
        limits.follow_call(tool_call);
    }
}

pub(crate) fn mcp_approval_elicitation_reply(
    delegation: Option<&SessionDelegation>,
    rpc_id: &Value,
    params: &Value,
) -> Option<Value> {
    if delegation?.control.shared().checks_citations() {
        return Some(decision_reply(rpc_id, "decline", None));
    }
    let mode_ok = match params.get("mode") {
        None | Some(Value::Null) => true,
        Some(value) => value.as_str() == Some("form"),
    };
    if !mode_ok {
        return None;
    }
    if !crate::orchestration::permission::targets_builtin_subagent_server(params) {
        let shared = delegation?.control.shared();
        let refused = mcp_server_extraction(&Value::Null, params).is_some()
            && shared
                .tool_limits()
                .is_some_and(|limits| limits.reason_to_refuse(params).is_some());
        return refused.then(|| decision_reply(rpc_id, "decline", None));
    }
    let content = accept_content(params.get("requestedSchema").unwrap_or(&Value::Null));
    Some(decision_reply(rpc_id, "accept", Some(content)))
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
            "integer" | "number" => field.get("minimum").cloned().unwrap_or_else(|| json!(0)),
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
    let redacted = redact_update(
        &serde_json::Value::String(format!("{error:#}")),
        &[
            delegation.control.token().to_owned(),
            delegation.control.endpoint().location,
        ],
    );
    let text = redacted
        .as_str()
        .map_or_else(|| t!(DELEGATED_OPERATION_FAILED).to_string(), str::to_owned);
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
            delegation.control.endpoint().location,
        ],
    )
}

fn json_result(rpc_id: &Value, option: Option<&str>) -> Value {
    acpc_protocol::rpc::result(
        rpc_id,
        &json!({"outcome":{"outcome":"selected","optionId":option}}),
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
