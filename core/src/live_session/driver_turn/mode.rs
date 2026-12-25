use acpc_protocol::capabilities::{SessionConfigOption, SessionControls};
use serde_json::{Value, json};

use super::{DriverInput, Event, MODE_CHANGE_FAILED, Session, t};
use crate::approvals::DecisionBroker;
use crate::live_session::handle::Shared;

pub(in crate::live_session) async fn follow_lead_update(
    shared: &Shared,
    broker: &DecisionBroker,
    update: Value,
) -> Vec<Value> {
    let kind = update.get("sessionUpdate").and_then(Value::as_str);
    let reports_mode = kind == Some("current_mode_update");
    let reports_options = kind == Some("config_option_update");
    if !reports_mode
        && !reports_options
        && !matches!(
            kind,
            Some("available_commands_update" | "current_model_update")
        )
    {
        return vec![update];
    }
    let entered = apply_lead_controls(shared, &update).await;
    let pending = shared.desired_mode_pending.lock().await;
    let mut in_force = shared.desired_mode.lock().await;
    if let Some(mode) = entered.filter(|_| !*pending) {
        let policy = shared.controls.read().await.classify_mode(&mode);
        broker.follow_harness_policy(policy).await;
        *in_force = Some(mode);
    }
    match in_force.as_deref().map(mode_update) {
        Some(shown) if reports_mode => vec![shown],
        Some(shown) if reports_options => vec![update, shown],
        _ => vec![update],
    }
}

async fn apply_lead_controls(shared: &Shared, update: &Value) -> Option<String> {
    let mut controls = shared.controls.write().await;
    let before = native_mode(&controls);
    controls.apply_session_update(update);
    native_mode(&controls).filter(|mode| before.as_ref() != Some(mode))
}

fn native_mode(controls: &SessionControls) -> Option<String> {
    controls
        .mode_option()
        .and_then(SessionConfigOption::current_value_str)
        .map(str::to_owned)
}

fn mode_update(mode: &str) -> Value {
    json!({
        "sessionUpdate": "current_mode_update",
        "currentModeId": mode,
    })
}

pub(super) async fn apply_deferred_mode(session: &mut Session, input: &DriverInput) {
    let pending_mode = {
        let mut pending = input.shared.desired_mode_pending.lock().await;
        if *pending {
            *pending = false;
            input.shared.desired_mode.lock().await.clone()
        } else {
            None
        }
    };
    if let Some(desired) = pending_mode {
        match session.set_mode(&desired).await {
            Ok(resolved) => {
                *input.shared.desired_mode.lock().await = Some(resolved.clone());
                input
                    .broker
                    .set_policy(session.controls().classify_mode(&resolved))
                    .await;
                let _ = input
                    .store
                    .append(
                        input.logical_session_id,
                        Event::AgentUpdate {
                            update: mode_update(&resolved),
                        },
                    )
                    .await;
            }
            Err(mode_error) => {
                crate::diagnostics::log_error(
                    "live_session",
                    "mode_change_failed",
                    format!("deferred mode change failed: {mode_error:#}"),
                    &crate::diagnostics::LogFields::new()
                        .session(input.logical_session_id.to_string()),
                );
                let actual = session.approval_policy().map(str::to_owned).or_else(|| {
                    session
                        .controls()
                        .mode_option()
                        .and_then(|option| option.current_value_str().map(str::to_owned))
                });
                if let Some(actual) = actual {
                    *input.shared.desired_mode.lock().await = Some(actual.clone());
                    input
                        .broker
                        .set_policy(session.controls().classify_mode(&actual))
                        .await;
                    let _ = input
                        .store
                        .append(
                            input.logical_session_id,
                            Event::AgentUpdate {
                                update: mode_update(&actual),
                            },
                        )
                        .await;
                } else {
                    *input.shared.desired_mode.lock().await = None;
                }
                let _ = input
                    .store
                    .append(
                        input.logical_session_id,
                        Event::AgentUpdate {
                            update: json!({
                                "sessionUpdate": "session_notice",
                                "message": t!(
                                    MODE_CHANGE_FAILED,
                                    error = mode_error
                                )
                                .to_string(),
                            }),
                        },
                    )
                    .await;
            }
        }
    }
}
