use std::sync::Arc;

use rust_i18n::t;
use serde_json::json;

use crate::approvals::broker::ApprovalOpening;
use crate::approvals::elicitation_request::decision_reply;
use crate::approvals::permission_request::reply as permission_reply;
use crate::orchestration::control::{
    ActiveContext, AssignmentReview, ControlShared, ReviewExpectation, ReviewReopen,
};
use crate::orchestration::projection::{publish, scoped};
use crate::orchestration::strings::WORKER_REVIEW_UNANSWERED;
use crate::turn_queue::CancellationOrigin;

pub(crate) async fn restore_review(
    shared: &ControlShared,
    active: &ActiveContext,
    handle: String,
    review: crate::orchestration::control::AssignmentReview,
) {
    let mut state = shared.state.lock().await;
    if let Some(entry) = state.assignments.get_mut(&handle)
        && entry.parent_scope == active.scope
        && entry.generation == active.generation
    {
        entry.reviews.insert(review.ticket.clone(), review);
    }
}

pub(crate) struct ReviewEscalationFailure {
    pub(crate) message: String,
    pub(crate) review: Option<Box<AssignmentReview>>,
}

pub(crate) async fn escalate_review(
    shared: &Arc<ControlShared>,
    mut review: AssignmentReview,
    active: &ActiveContext,
) -> Result<(), ReviewEscalationFailure> {
    let Some(parent) = shared.parent() else {
        return Box::pin(escalate_to_user(active, review)).await;
    };
    review.revision = review.revision.saturating_add(1);
    let mut state = parent.control.state.lock().await;
    let Some(entry) = state
        .assignments
        .get_mut(&parent.assignment_handle)
        .filter(|entry| entry.live())
    else {
        return Err(ReviewEscalationFailure {
            message: "parent assignment is no longer available for escalation".to_owned(),
            review: Some(Box::new(review)),
        });
    };
    review.blocked_agents.push(entry.open_reviews.clone());
    entry.reviews.insert(review.ticket.clone(), review);
    drop(state);
    parent.control.notify_changed();
    Ok(())
}

pub(crate) async fn escalate_to_user(
    active: &ActiveContext,
    review: AssignmentReview,
) -> Result<(), ReviewEscalationFailure> {
    let Some(broker) = active.sender.broker.as_ref() else {
        return Err(ReviewEscalationFailure {
            message: "no user decision channel is available for escalation".to_owned(),
            review: Some(Box::new(review)),
        });
    };
    escalate_review_to_user(broker, review).await
}

pub(crate) async fn escalate_stalled_reviews(
    shared: &Arc<ControlShared>,
    scope: &str,
    generation: uuid::Uuid,
) -> usize {
    let (active, drained) = {
        let mut state = shared.state.lock().await;
        let active = state
            .active
            .clone()
            .filter(|active| active.scope == scope && active.generation == generation);
        let mut drained = Vec::new();
        for (handle, entry) in &mut state.assignments {
            if entry.parent_scope != scope || entry.generation != generation {
                continue;
            }
            let reviews = std::mem::take(&mut entry.reviews);
            drained.extend(reviews.into_values().map(|review| (handle.clone(), review)));
        }
        (active, drained)
    };
    let mut escalated = 0usize;
    for (handle, review) in drained {
        let outcome = match active.as_ref() {
            Some(active) => Box::pin(escalate_review(shared, review, active)).await,
            None => Err(ReviewEscalationFailure {
                message: "subagent delegation is not active for the stalled review".to_owned(),
                review: Some(Box::new(review)),
            }),
        };
        match outcome {
            Ok(()) => escalated += 1,
            Err(failure) => {
                if let Some(review) = failure.review {
                    cancel_stalled_review(shared, active.as_ref(), &handle, *review).await;
                }
            }
        }
    }
    shared.notify_changed();
    escalated
}

async fn cancel_stalled_review(
    shared: &Arc<ControlShared>,
    active: Option<&ActiveContext>,
    handle: &str,
    review: AssignmentReview,
) {
    let reply = match &review.expectation {
        ReviewExpectation::Permission { .. } => permission_reply(&review.rpc_id, None),
        ReviewExpectation::Form { .. } => decision_reply(&review.rpc_id, "cancel", None),
    };
    let _ = review.response.send(reply);
    let Some(active) = active else {
        return;
    };
    let cancelled = {
        let state = shared.state.lock().await;
        let entry = state.assignments.get(handle).filter(|entry| {
            entry.parent_scope == active.scope
                && entry.generation == active.generation
                && entry.live()
        });
        if let Some(entry) = entry {
            entry
                .cancellation
                .cancel(CancellationOrigin::ReviewEscalationStalled);
        }
        entry.is_some()
    };
    if cancelled {
        shared.notify_changed();
        let notice = json!({
            "sessionUpdate": "notice",
            "severity": "warning",
            "message": t!(WORKER_REVIEW_UNANSWERED),
        });
        let _ = publish(&active.sender, scoped(handle, notice)).await;
    }
}

pub(crate) async fn escalate_review_to_user(
    broker: &crate::approvals::DecisionBroker,
    review: AssignmentReview,
) -> Result<(), ReviewEscalationFailure> {
    let scoped = broker.scoped_with_origin(review.scope, review.actor.clone());
    let opening = match &review.reopen {
        ReviewReopen::Permission { params, version } => scoped
            .open_request(review.rpc_id.clone(), params, *version)
            .await
            .map_err(|error| error.to_string()),
        ReviewReopen::Form { params, native_id } => scoped
            .open_form(review.rpc_id.clone(), params, native_id)
            .await
            .map_err(|error| error.to_string()),
    };
    let opening = match opening {
        Ok(opening) => opening,
        Err(error) => {
            return Err(ReviewEscalationFailure {
                message: error,
                review: Some(Box::new(review)),
            });
        }
    };
    let AssignmentReview {
        rpc_id,
        expectation,
        response,
        blocked_agents,
        ..
    } = review;
    let cancelled = match expectation {
        ReviewExpectation::Permission { .. } => permission_reply(&rpc_id, None),
        ReviewExpectation::Form { .. } => decision_reply(&rpc_id, "cancel", None),
    };
    match opening {
        ApprovalOpening::Reply(reply) | ApprovalOpening::NotShown { reply, .. } => {
            let _ = response.send(reply);
        }
        ApprovalOpening::Pending { response: reopened } => {
            tokio::spawn(async move {
                let reply = reopened.await.unwrap_or(cancelled);
                let _ = response.send(reply);
                drop(blocked_agents);
            });
        }
        ApprovalOpening::Ignored => {
            let _ = response.send(cancelled);
        }
    }
    Ok(())
}
