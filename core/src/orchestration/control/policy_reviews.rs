use std::sync::Arc;

use acpc_protocol::orchestration::AssignmentLifecycle;

use crate::orchestration::control::ControlShared;

pub(crate) async fn watch_policy_reviews(
    shared: Arc<ControlShared>,
    broker: crate::approvals::DecisionBroker,
    epoch: u64,
) {
    use acpc_protocol::approval_mode::ApprovalPolicy;

    let mut watch = broker.subscribe_policy();
    loop {
        if watch.changed().await.is_err() {
            return;
        }
        let policy = *watch.borrow();
        if policy == ApprovalPolicy::Auto {
            continue;
        }
        let reviews = {
            let mut state = shared.state.lock().await;
            if state.policy_watcher_epoch != epoch {
                return;
            }
            let mut drained = Vec::new();
            for entry in state.assignments.values_mut() {
                let tickets = entry
                    .reviews
                    .iter()
                    .filter(|(_, review)| {
                        matches!(
                            review.kind,
                            acpc_protocol::orchestration::SubagentReviewKind::Permission
                        )
                    })
                    .map(|(ticket, _)| ticket.clone())
                    .collect::<Vec<_>>();
                for ticket in tickets {
                    if let Some(review) = entry.reviews.remove(&ticket) {
                        drained.push(review);
                    }
                }
                if entry.state == AssignmentLifecycle::WaitingForReview
                    && entry.reviews.is_empty()
                    && entry.live()
                {
                    entry.state = AssignmentLifecycle::Running;
                }
            }
            drained
        };
        if reviews.is_empty() {
            continue;
        }
        shared.notify_changed();
        for review in reviews {
            let ticket = review.ticket.clone();
            let handle = review.origin_handle.clone();
            if let Err(failure) =
                crate::orchestration::review_escalation::escalate_review_to_user(&broker, review)
                    .await
                && let Some(review) = failure.review
            {
                let mut state = shared.state.lock().await;
                if let Some(entry) = state.assignments.get_mut(&handle)
                    && entry.live()
                {
                    entry.reviews.insert(ticket, *review);
                }
            }
        }
        shared.notify_changed();
    }
}
