use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::elicitation::ElicitationCard;
use acpc_protocol::events::Event;
use rust_i18n::t;
use serde_json::Value;
use tokio::sync::oneshot;
use uuid::Uuid;

use super::strings::{
    LEAD_ACTOR, PERMISSION_NOT_SHOWN, QUESTION_NOT_SHOWN, TOO_MANY_OPEN_QUESTIONS,
};
pub(crate) use crate::approvals::broker_state::ApprovalOpening;
use crate::approvals::broker_state::{
    DecisionState, PENDING_LIMIT, PendingDecision, PendingForm, duplicate_rpc, next_sequence,
    policy_allows, push_resolved, too_many_open_questions,
};
use crate::approvals::elicitation_request::{
    cancel_reply, cancel_reply_with_reason, form_title, invalid_params, parse_form,
};
use crate::approvals::permission_request::{
    PermissionRequest, SessionGrantKey, parse_request, reply, requested_title,
};
use crate::approvals::review_routing::{RoutedFormReview, RoutedPermissionReview};

use crate::approvals::broker::{DecisionBroker, bounded_detail, bounded_text};
use crate::diagnostics::{LogFields, log_error};

fn log_broker_event(event: &str, message: impl Into<String>, contents: serde_json::Value) {
    log_error(
        "approvals",
        event,
        message,
        &LogFields::new().contents(contents),
    );
}

mod form;
mod permission;
mod posture;

use crate::approvals::posture::PostureDecision;
use form::{FormPreparation, prepare_form_open};
use permission::{PreparedPermission, prepare_permission_open};

enum NextStep {
    Cancel,
    Deny(String),
    Approve(ApprovalPolicy, bool),
    Review,
    Ask,
}

impl DecisionBroker {
    pub(crate) async fn open_request(
        &self,
        rpc_id: Value,
        params: &Value,
        version: acpc_protocol::negotiation::Version,
    ) -> anyhow::Result<ApprovalOpening> {
        let (PreparedPermission { request, rpc_key }, step) = {
            let mut state = self.state.lock().await;
            let prepared = match prepare_permission_open(self, &mut state, &rpc_id, params, version)
            {
                Ok(prepared) => prepared,
                Err(opening) => return Ok(opening),
            };
            let step = self.next_step(&state, &prepared.request);
            if matches!(step, NextStep::Cancel | NextStep::Deny(_)) {
                state
                    .opening_rpc
                    .remove(&(self.scope, prepared.rpc_key.clone()));
            }
            (prepared, step)
        };
        match step {
            NextStep::Cancel => Ok(ApprovalOpening::Reply(reply(&rpc_id, None))),
            NextStep::Deny(reason) => {
                self.deny_under_posture(request, rpc_id, rpc_key, reason)
                    .await
            }
            NextStep::Review => {
                let call = permission::PermissionCall {
                    rpc_id,
                    rpc_key,
                    params,
                    version,
                };
                self.route_permission_review(&request, call).await
            }
            NextStep::Approve(policy, grant_matched) => {
                self.auto_approve_permission(request, rpc_id, rpc_key, grant_matched, policy)
                    .await
            }
            NextStep::Ask => {
                self.queue_permission_request(request, params, version, rpc_key)
                    .await
            }
        }
    }

    fn next_step(&self, state: &DecisionState, request: &PermissionRequest) -> NextStep {
        let approvable = request.allow_once.is_some() || request.allow_always.is_some();
        let decision = self.posture.as_ref().map(|posture| {
            posture.decide(
                request.grant_key.as_ref(),
                request.workspace_edit,
                &request.write_paths,
                request.web,
            )
        });
        match decision {
            Some(PostureDecision::Deny { reason }) => return NextStep::Deny(reason),
            Some(PostureDecision::Approve) if !approvable => return NextStep::Cancel,
            _ => {}
        }
        let grant_matched = self
            .grant_for(request)
            .is_some_and(|grant| state.grants.contains(&grant));
        let policy = state.policy;
        let approved = approvable
            && (self.posture.is_some()
                || grant_matched
                || policy_allows(policy, request.workspace_edit, self.native_auto()));
        if approved {
            NextStep::Approve(policy, grant_matched)
        } else if policy == ApprovalPolicy::Auto && self.review_router.is_some() {
            NextStep::Review
        } else {
            NextStep::Ask
        }
    }

    pub(crate) async fn open_form(
        &self,
        rpc_id: Value,
        params: &Value,
        native_id: &str,
    ) -> anyhow::Result<ApprovalOpening> {
        let preparation = prepare_form_open(
            self,
            &mut *self.state.lock().await,
            &rpc_id,
            params,
            native_id,
        );
        let prepared = match preparation {
            FormPreparation::Ready(prepared) => prepared,
            FormPreparation::Opening(opening) => return Ok(opening),
        };
        if self.review_router.is_some() {
            return self
                .route_form_review(prepared, rpc_id, params, native_id)
                .await;
        }
        if self.posture.is_some() {
            return self
                .deny_headless_form(prepared.card, rpc_id, prepared.rpc_key)
                .await;
        }
        self.queue_form(prepared, rpc_id).await
    }
}
