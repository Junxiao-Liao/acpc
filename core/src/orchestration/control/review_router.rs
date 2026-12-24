use super::{Value, Uuid, ReviewExpectation, ReviewReopen, ParentReviewRouter, oneshot, AssignmentReview, AssignmentLifecycle, DecisionReviewRouter, RoutedPermissionReview, ReviewOpenFuture, RoutedFormReview, ReviewCancelFuture, permission_reply, decision_reply};

struct OpenReviewRequest {
    kind: acpc_protocol::orchestration::SubagentReviewKind,
    actor: String,
    title: String,
    detail: String,
    rpc_id: Value,
    scope: Uuid,
    expectation: ReviewExpectation,
    reopen: ReviewReopen,
}

impl ParentReviewRouter {
    async fn open_review(
        &self,
        request: OpenReviewRequest,
    ) -> Result<oneshot::Receiver<Value>, String> {
        let OpenReviewRequest {
            kind,
            actor,
            title,
            detail,
            rpc_id,
            scope,
            expectation,
            reopen,
        } = request;
        let (sender, receiver) = oneshot::channel();
        let ticket = Uuid::new_v4().to_string();
        let review = AssignmentReview {
            ticket: ticket.clone(),
            kind,
            actor,
            title,
            detail,
            revision: 0,
            rpc_id,
            scope,
            origin_handle: self.assignment_handle.clone(),
            origin_worker: self.worker.clone(),
            expectation,
            reopen,
            response: sender,
        };
        let mut state = self.shared.state.lock().await;
        let Some(entry) = state.assignments.get_mut(&self.assignment_handle) else {
            return Err("parent assignment is no longer active".to_owned());
        };
        if entry.parent_scope != self.parent_scope
            || entry.generation != self.generation
            || !entry.live()
        {
            return Err("parent assignment is no longer active".to_owned());
        }
        entry.state = AssignmentLifecycle::WaitingForReview;
        entry.reviews.insert(ticket, review);
        drop(state);
        self.shared.notify_changed();
        Ok(receiver)
    }
}

impl DecisionReviewRouter for ParentReviewRouter {
    fn open_permission_review<'a>(
        &'a self,
        review: RoutedPermissionReview,
    ) -> ReviewOpenFuture<'a> {
        Box::pin(async move {
            self.open_review(OpenReviewRequest {
                kind: acpc_protocol::orchestration::SubagentReviewKind::Permission,
                actor: review.actor,
                title: review.title,
                detail: review.detail,
                rpc_id: review.rpc_id.clone(),
                scope: review.scope,
                expectation: ReviewExpectation::Permission {
                    allow_once: review.allow_once,
                    reject_once: review.reject_once,
                },
                reopen: ReviewReopen::Permission {
                    params: review.params,
                    version: review.version,
                },
            })
            .await
        })
    }

    fn open_form_review<'a>(&'a self, review: RoutedFormReview) -> ReviewOpenFuture<'a> {
        Box::pin(async move {
            self.open_review(OpenReviewRequest {
                kind: acpc_protocol::orchestration::SubagentReviewKind::Question,
                actor: review.actor,
                title: review.title,
                detail: review.detail,
                rpc_id: review.rpc_id.clone(),
                scope: review.scope,
                expectation: ReviewExpectation::Form {
                    schema: review.schema,
                },
                reopen: ReviewReopen::Form {
                    params: review.params,
                    native_id: review.native_id,
                },
            })
            .await
        })
    }

    fn cancel_rpc_review<'a>(&'a self, rpc_id: &'a Value) -> ReviewCancelFuture<'a> {
        Box::pin(async move {
            let removed = {
                let mut state = self.shared.state.lock().await;
                let mut removed = None;
                for entry in state.assignments.values_mut() {
                    let ticket = entry
                        .reviews
                        .iter()
                        .find(|(_, review)| review.rpc_id == *rpc_id)
                        .map(|(ticket, _)| ticket.clone());
                    if let Some(ticket) = ticket {
                        removed = entry.reviews.remove(&ticket);
                        break;
                    }
                }
                removed
            };
            if let Some(review) = removed {
                let reply = match &review.expectation {
                    ReviewExpectation::Permission { .. } => {
                        permission_reply(&review.rpc_id, None)
                    }
                    ReviewExpectation::Form { .. } => {
                        decision_reply(&review.rpc_id, "cancel", None)
                    }
                };
                let _ = review.response.send(reply);
                self.shared.notify_changed();
            }
            Ok(())
        })
    }
}
