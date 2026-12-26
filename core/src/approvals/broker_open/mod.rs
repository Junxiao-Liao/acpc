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

fn log_broker_event(event: &str, message: impl Into<String>, details: serde_json::Value) {
    log_error(
        "approvals",
        event,
        message,
        &LogFields::new().details(details),
    );
}

mod form;
mod permission;
mod posture;

use form::{FormPreparation, prepare_form_open};
use permission::{PreparedPermission, prepare_permission_open};

impl DecisionBroker {
    pub(crate) async fn open_request(
        &self,
        rpc_id: Value,
        params: &Value,
        version: acpc_protocol::negotiation::Version,
    ) -> anyhow::Result<ApprovalOpening> {
        let mut state = self.state.lock().await;
        let PreparedPermission { request, rpc_key } =
            match prepare_permission_open(self, &mut state, &rpc_id, params, version) {
                Ok(prepared) => prepared,
                Err(opening) => return Ok(opening),
            };
        if let Some(posture) = self.posture.clone() {
            let decision = posture.decide(
                request.grant_key.as_ref(),
                request.workspace_edit,
                &request.write_paths,
                request.web,
            );
            let approvable = request.allow_once.is_some() || request.allow_always.is_some();
            match decision {
                crate::approvals::posture::PostureDecision::Approve if approvable => {}
                crate::approvals::posture::PostureDecision::Approve => {
                    state.opening_rpc.remove(&(self.scope, rpc_key.clone()));
                    return Ok(ApprovalOpening::Reply(reply(&rpc_id, None)));
                }
                crate::approvals::posture::PostureDecision::Deny { reason } => {
                    state.opening_rpc.remove(&(self.scope, rpc_key.clone()));
                    return self
                        .deny_under_posture(state, request, rpc_id, rpc_key, reason)
                        .await;
                }
            }
        }
        let grant_matched = self
            .grant_for(&request)
            .is_some_and(|grant| state.grants.contains(&grant));
        let approvable = request.allow_once.is_some() || request.allow_always.is_some();
        let posture_approved = self.posture.is_some();
        let policy = state.policy;
        let auto_grant = approvable
            && (posture_approved
                || grant_matched
                || policy_allows(policy, request.workspace_edit, self.native_auto()));
        if policy == ApprovalPolicy::Auto && !auto_grant && self.review_router.is_some() {
            return self
                .route_permission_review(
                    state,
                    &request,
                    permission::PermissionCall {
                        rpc_id,
                        rpc_key,
                        params,
                        version,
                    },
                )
                .await;
        }
        if auto_grant {
            drop(state);
            return self
                .auto_approve_permission(request, rpc_id, rpc_key, grant_matched, policy)
                .await;
        }
        drop(state);
        self.queue_permission_request(request, params, version, rpc_key)
            .await
    }

    pub(crate) async fn open_form(
        &self,
        rpc_id: Value,
        params: &Value,
        native_id: &str,
    ) -> anyhow::Result<ApprovalOpening> {
        let mut state = self.state.lock().await;
        let prepared = match prepare_form_open(self, &mut state, &rpc_id, params, native_id) {
            FormPreparation::Ready(prepared) => prepared,
            FormPreparation::Opening(opening) => return Ok(opening),
        };
        if self.review_router.is_some() {
            return self
                .route_form_review(state, prepared, rpc_id, params, native_id)
                .await;
        }
        if self.posture.is_some() {
            drop(state);
            return self
                .deny_headless_form(prepared.card, rpc_id, prepared.rpc_key)
                .await;
        }
        drop(state);
        self.queue_form(prepared, rpc_id).await
    }
}
