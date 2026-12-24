use serde_json::{Value, json};

use crate::fake_acp_runtime::{Shared, StepContext, expand_value_with_vars, expand_with_vars};
use crate::fake_acp_spec::CostSpec;

pub(crate) fn send_state(
    shared: &Shared,
    context: &StepContext,
    state: &str,
    stop_reason: Option<&str>,
) {
    let mut update = json!({"sessionUpdate": "state_update", "state": state});
    if let Some(reason) = stop_reason {
        update["stopReason"] = json!(reason);
    }
    shared.notify(&context.session_id, &update);
}

pub(crate) fn send_text(shared: &Shared, context: &StepContext, text: &str) {
    shared.notify(
        &context.session_id,
        &json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": expand_with_vars(shared, text, context)},
        }),
    );
}

pub(crate) fn send_chunks(
    shared: &Shared,
    context: &StepContext,
    pieces: &[String],
    message_id: Option<&str>,
) {
    for piece in pieces {
        let mut update = json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": expand_with_vars(shared, piece, context)},
        });
        if let Some(message_id) = message_id {
            update["messageId"] = json!(expand_with_vars(shared, message_id, context));
        }
        shared.notify(&context.session_id, &update);
    }
}

pub(crate) fn send_snapshot(
    shared: &Shared,
    context: &StepContext,
    message_id: &str,
    content: &[Value],
) {
    shared.notify(
        &context.session_id,
        &json!({
            "sessionUpdate": "agent_message",
            "messageId": expand_with_vars(shared, message_id, context),
            "content": content
                .iter()
                .map(|item| expand_value_with_vars(shared, item, context))
                .collect::<Vec<_>>(),
        }),
    );
}

pub(crate) fn send_usage(
    shared: &Shared,
    context: &StepContext,
    used: u64,
    size: u64,
    cost: Option<&CostSpec>,
) {
    let mut update = json!({"sessionUpdate": "usage_update", "used": used, "size": size});
    if let Some(cost) = cost {
        update["cost"] = json!({"amount": cost.amount, "currency": cost.currency});
    }
    shared.notify(&context.session_id, &update);
}

pub(crate) fn send_notice(
    shared: &Shared,
    context: &StepContext,
    severity: &str,
    title: &str,
    description: Option<&str>,
) {
    let mut update = json!({
        "sessionUpdate": "notice",
        "severity": severity,
        "title": expand_with_vars(shared, title, context),
    });
    if let Some(description) = description {
        update["description"] = json!(expand_with_vars(shared, description, context));
    }
    shared.notify(&context.session_id, &update);
}
