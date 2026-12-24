use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::ElicitationCard;
use acpc_protocol::events::Event;
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::strings::LEAD_ACTOR;
pub(crate) use crate::approvals::broker_state::ApprovalOpening;
use crate::approvals::broker_state::{
    PENDING_LIMIT, PendingDecision, PendingForm, duplicate_rpc, next_sequence, pending_count,
    policy_allows, push_resolved,
};
use crate::approvals::elicitation_request::{
    cancel_reply, cancel_reply_with_reason, invalid_params, parse_form,
};
use crate::approvals::permission_request::{PermissionRequest, parse_request, reply};
use crate::approvals::review_routing::{RoutedFormReview, RoutedPermissionReview};

use crate::approvals::broker::{DecisionBroker, bounded_detail, bounded_text};
use crate::diagnostics::{LogFields, log_error};

fn log_broker_event(event: &str, message: impl Into<String>, details: serde_json::Value) {
    log_error(
        "approvals",
        event,
        message,
        LogFields::new().details(details),
    );
}

impl DecisionBroker {
    pub(crate) async fn open_request(
        &self,
        rpc_id: Value,
        params: &Value,
        version: acpc_protocol::negotiation::Version,
    ) -> anyhow::Result<ApprovalOpening> {
        let mut state = self.state.lock().await;
        let rpc_key = serde_json::to_string(&rpc_id).unwrap_or_default();
        if duplicate_rpc(&state, &rpc_id, self.scope)
            || state.opening_rpc.contains(&(self.scope, rpc_key.clone()))
        {
            return Ok(ApprovalOpening::Ignored);
        }
        let Some(mut request) = parse_request(rpc_id.clone(), params, version) else {
            log_broker_event(
                "permission_parse_rejected",
                "harness permission request could not be parsed and was auto-cancelled",
                serde_json::json!({"params": crate::diagnostics::redact_json_value(params)}),
            );
            return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
        };
        if let Some(origin) = &self.origin {
            request.card.origin = Some(origin.clone());
        } else if self.scope != self.logical_session_id {
            request.card.origin = Some(self.scope.to_string());
        }
        if pending_count(&state) + state.opening_rpc.len() >= PENDING_LIMIT {
            log_broker_event(
                "pending_limit_cancel",
                "permission request auto-cancelled because the pending approval limit is full",
                serde_json::json!({"pending_limit": PENDING_LIMIT}),
            );
            return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
        }
        state.opening_rpc.insert((self.scope, rpc_key.clone()));
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Debug,
            "approvals",
            "permission_opened",
            format!("permission request opened: {}", request.card.title),
            crate::diagnostics::LogFields::new().details(serde_json::json!({
                "decision_id": request.card.decision_id.to_string(),
                "title": request.card.title,
                "policy": format!("{:?}", state.policy),
                "workspace_edit": request.workspace_edit,
            })),
        );
        if let Some(posture) = self.posture.clone() {
            let decision = posture.decide(
                request.grant_key.as_ref(),
                request.workspace_edit,
                &request.write_paths,
            );
            let approvable = request.allow_once.is_some() || request.allow_always.is_some();
            match decision {
                crate::approvals::posture::PostureDecision::Approve if approvable => {}
                crate::approvals::posture::PostureDecision::Approve => {
                    state.opening_rpc.remove(&(self.scope, rpc_key.clone()));
                    return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
                }
                crate::approvals::posture::PostureDecision::Deny { reason } => {
                    state.opening_rpc.remove(&(self.scope, rpc_key.clone()));
                    return self
                        .deny_under_posture(state, request, rpc_id, rpc_key, reason)
                        .await;
                }
            }
        }
        let grant_matched = request
            .grant_key
            .as_ref()
            .is_some_and(|key| state.grants.contains(&(self.scope, key.clone())));
        let approvable = request.allow_once.is_some() || request.allow_always.is_some();
        let posture_approved = self.posture.is_some();
        let auto_grant = approvable
            && (posture_approved
                || grant_matched
                || policy_allows(
                    state.policy,
                    request.workspace_edit,
                    self.native_auto(),
                ));
        if state.policy == ApprovalPolicy::Auto
            && !auto_grant
            && let Some(router) = self.review_router.clone()
        {
            let actor = request.card.origin.clone().unwrap_or_else(|| {
                if self.scope == self.logical_session_id {
                    t!(LEAD_ACTOR).to_string()
                } else {
                    self.scope.to_string()
                }
            });
            let routed_title = request.card.title.clone();
            let routed = RoutedPermissionReview {
                rpc_id: rpc_id.clone(),
                scope: self.scope,
                actor,
                title: request.card.title.clone(),
                detail: bounded_detail(params),
                allow_once: request.allow_once.clone(),
                reject_once: request.reject_once.clone(),
                params: params.clone(),
                version,
            };
            drop(state);
            let opened = router.open_permission_review(routed).await;
            self.state
                .lock()
                .await
                .opening_rpc
                .remove(&(self.scope, rpc_key));
            return match opened {
                Ok(response) => Ok(ApprovalOpening::Pending { response }),
                Err(error) => {
                    log_broker_event(
                        "review_router_cancel",
                        format!(
                            "permission review routing failed and was auto-cancelled: {error:#}"
                        ),
                        serde_json::json!({"title": routed_title}),
                    );
                    Ok(ApprovalOpening::Reply(reply(rpc_id, None)))
                }
            };
        }
        if auto_grant {
            crate::diagnostics::log(
                crate::diagnostics::LogLevel::Info,
                "approvals",
                "permission_auto_approved",
                format!(
                    "permission auto-approved under {:?}: {}",
                    state.policy, request.card.title
                ),
                crate::diagnostics::LogFields::new().details(serde_json::json!({
                    "decision_id": request.card.decision_id.to_string(),
                    "title": request.card.title,
                    "policy": format!("{:?}", state.policy),
                })),
            );
            drop(state);
            let events = self
                .store
                .append_batch(
                    self.logical_session_id,
                    vec![
                        Event::PermissionRequested {
                            card: request.card.clone(),
                        },
                        Event::PermissionResolved {
                            decision_id: request.card.decision_id,
                            decision: PermissionDecision::Approve,
                        },
                    ],
                )
                .await;
            let events = match events {
                Ok(events) => events,
                Err(error) => {
                    self.state
                        .lock()
                        .await
                        .opening_rpc
                        .remove(&(self.scope, rpc_key));
                    return Err(error);
                }
            };
            let mut state = self.state.lock().await;
            state.opening_rpc.remove(&(self.scope, rpc_key));
            push_resolved(&mut state, request.card.decision_id);
            for event in events {
                let _ = self.notifications.send(event);
            }
            let option = if grant_matched {
                request
                    .allow_always
                    .as_deref()
                    .or(request.allow_once.as_deref())
            } else {
                request
                    .allow_once
                    .as_deref()
                    .or(request.allow_always.as_deref())
            };
            return Ok(ApprovalOpening::Reply(reply(rpc_id, option)));
        }
        drop(state);
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::PermissionRequested {
                    card: request.card.clone(),
                },
            )
            .await;
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.state
                    .lock()
                    .await
                    .opening_rpc
                    .remove(&(self.scope, rpc_key));
                return Err(error);
            }
        };
        let decision_id = request.card.decision_id;
        let (sender, response) = oneshot::channel();
        let mut state = self.state.lock().await;
        state.opening_rpc.remove(&(self.scope, rpc_key));
        let sequence = next_sequence(&mut state);
        state.pending.insert(
            decision_id,
            PendingDecision {
                scope: self.scope,
                rpc_id: request.rpc_id,
                card: request.card,
                allow_once: request.allow_once,
                reject_once: request.reject_once,
                allow_always: request.allow_always,
                grant_key: request.grant_key,
                workspace_edit: request.workspace_edit,
                native_auto: self.native_auto(),
                response: sender,
                sequence,
                params: params.clone(),
                version,
                router: self.review_router.clone(),
            },
        );
        let _ = self.notifications.send(event);
        Ok(ApprovalOpening::Pending { response })
    }

    async fn deny_under_posture(
        &self,
        state: tokio::sync::MutexGuard<'_, crate::approvals::broker_state::DecisionState>,
        request: PermissionRequest,
        rpc_id: Value,
        rpc_key: String,
        reason: String,
    ) -> anyhow::Result<ApprovalOpening> {
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "approvals",
            "posture_denied",
            format!(
                "permission denied by headless posture: {}",
                request.card.title
            ),
            crate::diagnostics::LogFields::new().details(serde_json::json!({
                "decision_id": request.card.decision_id.to_string(),
                "title": request.card.title,
                "reason": reason,
            })),
        );
        drop(state);
        let decision_id = request.card.decision_id;
        let reject = request.reject_once.clone();
        let events = self
            .store
            .append_batch(
                self.logical_session_id,
                vec![
                    Event::PermissionRequested {
                        card: request.card.clone(),
                    },
                    Event::PermissionResolved {
                        decision_id,
                        decision: PermissionDecision::Deny,
                    },
                ],
            )
            .await;
        let events = match events {
            Ok(events) => events,
            Err(error) => {
                self.state
                    .lock()
                    .await
                    .opening_rpc
                    .remove(&(self.scope, rpc_key));
                return Err(error);
            }
        };
        let mut state = self.state.lock().await;
        push_resolved(&mut state, decision_id);
        drop(state);
        for event in events {
            let _ = self.notifications.send(event);
        }
        let mut response = match reject.as_deref() {
            Some(option) => serde_json::json!({"outcome":{"outcome":"selected","optionId":option}}),
            None => serde_json::json!({"outcome":{"outcome":"cancelled"}}),
        };
        response["_meta"] = serde_json::json!({"reason": reason});
        Ok(ApprovalOpening::Reply(acpc_protocol::rpc::result(
            rpc_id, response,
        )))
    }

    pub(crate) async fn open_form(
        &self,
        rpc_id: Value,
        params: &Value,
        native_id: &str,
    ) -> anyhow::Result<ApprovalOpening> {
        let mut state = self.state.lock().await;
        let rpc_key = serde_json::to_string(&rpc_id).unwrap_or_default();
        if duplicate_rpc(&state, &rpc_id, self.scope)
            || state.opening_rpc.contains(&(self.scope, rpc_key.clone()))
        {
            return Ok(ApprovalOpening::Ignored);
        }
        let Ok(schema) = parse_form(params, native_id) else {
            log_broker_event(
                "form_parse_rejected",
                "harness elicitation form could not be parsed and was rejected",
                serde_json::json!({"params": crate::diagnostics::redact_json_value(params)}),
            );
            return Ok(ApprovalOpening::Reply(invalid_params(rpc_id)));
        };
        if pending_count(&state) + state.opening_rpc.len() >= PENDING_LIMIT {
            log_broker_event(
                "pending_limit_cancel",
                "elicitation form auto-cancelled because the pending approval limit is full",
                serde_json::json!({"pending_limit": PENDING_LIMIT}),
            );
            return Ok(ApprovalOpening::Reply(cancel_reply(rpc_id)));
        }
        state.opening_rpc.insert((self.scope, rpc_key.clone()));
        let card = ElicitationCard {
            decision_id: Uuid::new_v4(),
            message: schema.message.clone(),
        };
        if let Some(router) = self.review_router.clone() {
            let actor = self.origin.clone().unwrap_or_else(|| {
                if self.scope == self.logical_session_id {
                    t!(LEAD_ACTOR).to_string()
                } else {
                    self.scope.to_string()
                }
            });
            let schema_message = schema.message.clone();
            let view = schema.view(card.clone());
            let detail = serde_json::to_string(&view).unwrap_or_else(|_| schema.message.clone());
            let routed = RoutedFormReview {
                rpc_id: rpc_id.clone(),
                scope: self.scope,
                actor,
                title: schema.message.clone(),
                detail: bounded_text(&detail, 4096),
                schema,
                params: params.clone(),
                native_id: native_id.to_owned(),
            };
            drop(state);
            let opened = router.open_form_review(routed).await;
            self.state
                .lock()
                .await
                .opening_rpc
                .remove(&(self.scope, rpc_key));
            return match opened {
                Ok(response) => Ok(ApprovalOpening::Pending { response }),
                Err(error) => {
                    log_broker_event(
                        "review_router_cancel",
                        format!("form review routing failed and was auto-cancelled: {error:#}"),
                        serde_json::json!({"title": schema_message}),
                    );
                    Ok(ApprovalOpening::Reply(cancel_reply(rpc_id)))
                }
            };
        }
        if self.posture.is_some() {
            state.opening_rpc.remove(&(self.scope, rpc_key));
            drop(state);
            let denial = crate::approvals::posture::headless_form_denied();
            log_broker_event(
                "headless_form_cancel",
                denial.clone(),
                serde_json::json!({"title": card.message}),
            );
            let decision_id = card.decision_id;
            let events = self
                .store
                .append_batch(
                    self.logical_session_id,
                    vec![
                        Event::ElicitationRequested { card },
                        Event::ElicitationResolved {
                            decision_id,
                            outcome: acpc_protocol::elicitation::FormOutcome::Cancelled,
                            answers: None,
                        },
                    ],
                )
                .await?;
            for event in events {
                let _ = self.notifications.send(event);
            }
            return Ok(ApprovalOpening::Reply(cancel_reply_with_reason(
                rpc_id, &denial,
            )));
        }
        drop(state);
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::ElicitationRequested { card: card.clone() },
            )
            .await;
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.state
                    .lock()
                    .await
                    .opening_rpc
                    .remove(&(self.scope, rpc_key));
                return Err(error);
            }
        };
        let decision_id = card.decision_id;
        let (sender, response) = oneshot::channel();
        let mut state = self.state.lock().await;
        state.opening_rpc.remove(&(self.scope, rpc_key));
        let sequence = next_sequence(&mut state);
        state.forms.insert(
            decision_id,
            PendingForm {
                scope: self.scope,
                rpc_id,
                card,
                schema,
                response: sender,
                sequence,
            },
        );
        let _ = self.notifications.send(event);
        Ok(ApprovalOpening::Pending { response })
    }
}
