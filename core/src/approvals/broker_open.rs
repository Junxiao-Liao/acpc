use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::ElicitationCard;
use acpc_protocol::events::Event;
use serde_json::Value;
use tokio::sync::oneshot;
use uuid::Uuid;

pub(crate) use crate::approvals::broker_state::ApprovalOpening;
use crate::approvals::broker_state::{
    PENDING_LIMIT, PendingDecision, PendingForm, duplicate_rpc, next_sequence, pending_count,
    policy_allows, push_resolved,
};
use crate::approvals::elicitation_request::{cancel_reply, invalid_params, parse_form};
use crate::approvals::permission_request::{parse_request, reply};
use crate::approvals::review_routing::{RoutedFormReview, RoutedPermissionReview};

use crate::approvals::broker::{DecisionBroker, bounded_detail, bounded_text};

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
            return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
        };
        if let Some(origin) = &self.origin {
            request.card.origin = Some(origin.clone());
        } else if self.scope != self.logical_session_id {
            request.card.origin = Some(self.scope.to_string());
        }
        if pending_count(&state) + state.opening_rpc.len() >= PENDING_LIMIT {
            return Ok(ApprovalOpening::Reply(reply(rpc_id, None)));
        }
        if matches!(
            state.policy,
            ApprovalPolicy::Manual | ApprovalPolicy::AllowEdits
        ) {
            request.card.can_always_this_session = false;
        }
        state.opening_rpc.insert((self.scope, rpc_key.clone()));
        if state.policy == ApprovalPolicy::Auto
            && let Some(router) = self.review_router.clone()
        {
            let actor = request.card.origin.clone().unwrap_or_else(|| {
                if self.scope == self.logical_session_id {
                    "Lead".to_owned()
                } else {
                    self.scope.to_string()
                }
            });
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
                Err(_) => Ok(ApprovalOpening::Reply(reply(rpc_id, None))),
            };
        }
        let auto_grant = request.allow_once.is_some()
            && (policy_allows(state.policy, request.workspace_edit)
                || (state.policy == ApprovalPolicy::Auto
                    && request
                        .exact_action
                        .as_ref()
                        .is_some_and(|action| state.grants.contains(&(self.scope, *action)))));
        if auto_grant {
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
            return Ok(ApprovalOpening::Reply(reply(
                rpc_id,
                request.allow_once.as_deref(),
            )));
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
                exact_action: request.exact_action,
                workspace_edit: request.workspace_edit,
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
            return Ok(ApprovalOpening::Reply(invalid_params(rpc_id)));
        };
        if pending_count(&state) + state.opening_rpc.len() >= PENDING_LIMIT {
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
                    "Lead".to_owned()
                } else {
                    self.scope.to_string()
                }
            });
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
                Err(_) => Ok(ApprovalOpening::Reply(cancel_reply(rpc_id))),
            };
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
