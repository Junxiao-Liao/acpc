use super::{
    ActiveContext, Arc, AssignmentLifecycle, AssignmentReview, ControlShared, ReviewExpectation,
    ReviewResolutionOutput, ReviewResolutionStatus, ReviewResponse, decision_reply,
    escalate_review, output, permission_reply, restore_review,
};

pub(crate) async fn resolve_subagent_review(
    shared: Arc<ControlShared>,
    active: ActiveContext,
    ticket: String,
    response: ReviewResponse,
) -> Result<String, String> {
    let located = locate_pending_review(&shared, &active, &ticket).await;
    let Some((handle, review)) = located else {
        return Err(format!(
            "review ticket '{ticket}' is not pending (already resolved or invalid)"
        ));
    };
    let decision = decision_name(&response);
    let allowed = review.expectation.allowed_decisions();
    if !allowed.contains(&decision) {
        let message = format!(
            "decision '{decision}' is not allowed for ticket '{ticket}'; allowed decisions: {}",
            allowed.join(", ")
        );
        restore_review(&shared, &active, handle, review).await;
        return Err(message);
    }
    if matches!(response, ReviewResponse::Escalate) {
        return Box::pin(escalate_pending_review(
            &shared, &active, handle, review, ticket,
        ))
        .await;
    }
    let reply = match (&review.expectation, response) {
        (
            ReviewExpectation::Permission {
                allow_once,
                reject_once: _,
            },
            ReviewResponse::AllowOnce,
        ) => {
            let Some(option) = allow_once.as_deref() else {
                restore_review(&shared, &active, handle, review).await;
                return Err("review does not offer an allow-once response".to_owned());
            };
            permission_reply(&review.rpc_id, Some(option))
        }
        (ReviewExpectation::Permission { reject_once, .. }, ReviewResponse::Deny) => {
            permission_reply(&review.rpc_id, reject_once.as_deref())
        }
        (ReviewExpectation::Permission { .. }, ReviewResponse::Cancel) => {
            permission_reply(&review.rpc_id, None)
        }
        (ReviewExpectation::Form { schema }, ReviewResponse::Answer { content }) => {
            let Some(content) = content.as_object().cloned() else {
                restore_review(&shared, &active, handle, review).await;
                return Err("question answer must be a JSON object".to_owned());
            };
            if let Some((field, error)) = schema.content_error(&content) {
                restore_review(&shared, &active, handle, review).await;
                return Err(format!(
                    "invalid answer for ticket '{ticket}' at field '{field}': {error}"
                ));
            }
            decision_reply(&review.rpc_id, "accept", Some(content))
        }
        (ReviewExpectation::Form { .. }, ReviewResponse::Deny) => {
            decision_reply(&review.rpc_id, "decline", None)
        }
        (ReviewExpectation::Form { .. }, ReviewResponse::Cancel) => {
            decision_reply(&review.rpc_id, "cancel", None)
        }
        (_, _) => {
            restore_review(&shared, &active, handle, review).await;
            return Err("review response does not match the request kind".to_owned());
        }
    };
    if review.response.send(reply).is_err() {
        return Err("subagent review waiter is no longer active".to_owned());
    }
    let more_reviews = {
        let state = shared.state.lock().await;
        state
            .assignments
            .get(&handle)
            .is_some_and(|entry| !entry.reviews.is_empty())
    };
    if !more_reviews {
        shared
            .set_assignment_state(&handle, AssignmentLifecycle::Running)
            .await;
    }
    shared.notify_changed();
    output(ReviewResolutionOutput {
        ticket,
        status: ReviewResolutionStatus::Resolved,
    })
}

async fn escalate_pending_review(
    shared: &Arc<ControlShared>,
    active: &ActiveContext,
    handle: String,
    review: AssignmentReview,
    ticket: String,
) -> Result<String, String> {
    match Box::pin(escalate_review(shared, &handle, review, active)).await {
        Ok(()) => {
            shared.notify_changed();
            output(ReviewResolutionOutput {
                ticket,
                status: ReviewResolutionStatus::Resolved,
            })
        }
        Err(failure) => {
            if let Some(review) = failure.review {
                restore_review(shared, active, handle, *review).await;
            }
            shared.notify_changed();
            Err(failure.message)
        }
    }
}

async fn locate_pending_review(
    shared: &ControlShared,
    active: &ActiveContext,
    ticket: &str,
) -> Option<(String, AssignmentReview)> {
    let mut state = shared.state.lock().await;
    for (handle, entry) in &mut state.assignments {
        if entry.parent_scope != active.scope || entry.generation != active.generation {
            continue;
        }
        if entry.reviews.contains_key(ticket) {
            return entry
                .reviews
                .remove(ticket)
                .map(|review| (handle.clone(), review));
        }
    }
    None
}

fn decision_name(response: &ReviewResponse) -> &'static str {
    match response {
        ReviewResponse::AllowOnce => "allow_once",
        ReviewResponse::Deny => "deny",
        ReviewResponse::Escalate => "escalate",
        ReviewResponse::Answer { .. } => "answer",
        ReviewResponse::Cancel => "cancel",
    }
}
