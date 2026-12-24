use super::{t, Session, DriverInput, Event, MODE_CHANGE_FAILED};

pub(super) async fn apply_deferred_mode(
    session: &mut Session,
    input: &DriverInput,
) {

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
                                update: serde_json::json!({
                                    "sessionUpdate": "current_mode_update",
                                    "currentModeId": resolved,
                                }),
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
                                    update: serde_json::json!({
                                        "sessionUpdate": "current_mode_update",
                                        "currentModeId": actual,
                                    }),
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
                                update: serde_json::json!({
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
