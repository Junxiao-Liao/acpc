use super::{
    ActiveOrchestration, Arc, AssignmentLifecycle, AssignmentReview, ControlShared, IpcEndpoint,
    JoinSnapshot, JoinState, ParentLink, ResearchOperation, ResearchRole, ResearchSeat,
    SubagentOutcome, Tier, TierCandidate, Uuid, WorkerInvocation, operations,
};
use crate::local_events::LocalEventStore;
use crate::orchestration::projection::ProjectionMeta;
use crate::orchestration::redaction::redact_text;
use crate::research::AddedText;

use crate::orchestration::child::ChildSession;

impl ControlShared {
    pub(crate) fn invoke(
        self: &Arc<Self>,
        invocation: WorkerInvocation,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send>> {
        let shared = Arc::clone(self);
        Box::pin(async move {
            let operation = match &invocation {
                WorkerInvocation::Delegate { .. } => "delegate",
                WorkerInvocation::Message { .. } => "message_subagent",
                WorkerInvocation::ResolveReview { .. } => "resolve_subagent_review",
                WorkerInvocation::Cancel { .. } => "cancel_subagent",
                WorkerInvocation::Research(operation) => operation.action(),
                WorkerInvocation::Board(operation) => operation.action(),
            };
            crate::diagnostics::log(
                crate::diagnostics::LogLevel::Info,
                "orchestration",
                "subagent_invoke",
                format!("subagent operation {operation} invoked"),
                &crate::diagnostics::LogFields::new()
                    .details(serde_json::json!({"operation": operation})),
            );
            let active = {
                let state = shared.state.lock().await;
                state.active.clone()
            };
            let Some(active) = active else {
                return Err("subagent delegation is not active for the current turn".to_owned());
            };
            let delegates = !matches!(
                invocation,
                WorkerInvocation::Research(_) | WorkerInvocation::Board(_)
            );
            if active.tier == Tier::Worker && delegates {
                return Err("worker tiers cannot delegate further".to_owned());
            }
            let result = match invocation {
                WorkerInvocation::Delegate { tasks } => {
                    Box::pin(operations::delegate_subagents(
                        Arc::clone(&shared),
                        active,
                        tasks,
                    ))
                    .await
                }
                WorkerInvocation::Message { handle, message } => {
                    Box::pin(operations::message_subagent(
                        Arc::clone(&shared),
                        active,
                        handle,
                        message,
                    ))
                    .await
                }
                WorkerInvocation::ResolveReview { ticket, response } => {
                    Box::pin(operations::resolve_subagent_review(
                        Arc::clone(&shared),
                        active,
                        ticket,
                        response,
                    ))
                    .await
                }
                WorkerInvocation::Cancel { handle } => {
                    operations::cancel_subagent(Arc::clone(&shared), active, handle).await
                }
                WorkerInvocation::Research(operation) => shared.research(operation).await,
                WorkerInvocation::Board(operation) => shared.use_board(&active, operation).await,
            };
            let result = shared.with_added_text(result).await;
            if let Err(error) = result.as_ref() {
                crate::diagnostics::log(
                    crate::diagnostics::LogLevel::Warn,
                    "orchestration",
                    "subagent_rejected",
                    format!("subagent operation {operation} rejected: {error}"),
                    &crate::diagnostics::LogFields::new().details(serde_json::json!({
                        "operation": operation,
                        "error": error,
                    })),
                );
            }
            result
        })
    }

    pub(crate) fn endpoint(&self) -> IpcEndpoint {
        match self.endpoint.lock() {
            Ok(endpoint) => endpoint.clone(),
            Err(_) => IpcEndpoint::new(),
        }
    }

    pub(super) fn set_endpoint(&self, endpoint: IpcEndpoint) {
        if let Ok(mut current) = self.endpoint.lock() {
            *current = endpoint;
        }
    }

    pub(crate) fn set_parent(&self, parent: ParentLink) {
        if let Ok(mut current) = self.parent.lock() {
            *current = Some(parent);
        }
    }

    pub(crate) fn parent(&self) -> Option<ParentLink> {
        let parent = self.parent.lock().ok()?;
        parent.clone()
    }

    pub(crate) fn take_research_seat(&self, seat: ResearchSeat) {
        let _ = self.research.set(seat);
    }

    pub(crate) fn research_seat(&self) -> Option<&ResearchSeat> {
        self.research.get()
    }

    pub(crate) fn checks_citations(&self) -> bool {
        self.research_seat()
            .is_some_and(|seat| seat.role == ResearchRole::Checker)
    }

    pub(crate) fn offers_tools(&self, tier: Tier) -> bool {
        let researches = self.research_seat().is_some() && !self.checks_citations();
        researches || self.board_seat().is_some() || tier != Tier::Worker
    }

    pub(crate) fn set_added_text(&self, added_text: Option<Arc<AddedText>>) {
        *self
            .root_added_text
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = added_text;
    }

    pub(crate) fn added_text(&self) -> Option<Arc<AddedText>> {
        self.research_seat()
            .filter(|seat| seat.role == ResearchRole::Lead)
            .map(|seat| Arc::clone(&seat.handle.added_text))
            .or_else(|| {
                self.root_added_text
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .clone()
            })
    }

    async fn with_added_text(&self, result: Result<String, String>) -> Result<String, String> {
        let Some(text) = self.take_added_text().await else {
            return result;
        };
        let with_text = |result: String| format!("{result}\n\n{text}");
        result.map(with_text).map_err(with_text)
    }

    pub(crate) async fn take_added_text(&self) -> Option<String> {
        let added_text = self.added_text()?;
        let text = added_text.take().await;
        added_text.taken_text_is_sent().await;
        text
    }

    async fn research(&self, operation: ResearchOperation) -> Result<String, String> {
        let seat = self
            .research_seat()
            .filter(|seat| seat.may(&operation))
            .ok_or_else(|| format!("Unknown tool: {}", operation.action()))?;
        let secrets = [self.token.clone(), self.endpoint().location];
        let operation = operation.map_text(|text| redact_text(text, &secrets));
        seat.handle.apply(operation).await
    }

    pub(crate) fn offers_boards(&self) -> bool {
        self.research_seat().is_none() && self.tier.get() == Some(&Tier::Lead)
    }

    pub(super) fn offer_delegation(&self, active: &ActiveOrchestration, tier: Tier) {
        let _ = self.tier.set(tier);
        if let Ok(mut current) = self.candidates_to_choose_from.lock() {
            active
                .candidates_to_choose_from(active.tier_below(tier))
                .clone_into(&mut current);
        }
    }

    pub(crate) fn offered_candidates(&self) -> Vec<TierCandidate> {
        self.candidates_to_choose_from
            .lock()
            .map_or_default(|candidates| candidates.clone())
    }

    pub(crate) fn notify_changed(&self) {
        self.state_changed.notify_waiters();
    }

    pub(crate) async fn finish_assignment(
        &self,
        handle: &str,
        outcome: SubagentOutcome,
        outcome_consumed: bool,
    ) {
        let mut state = self.state.lock().await;
        if let Some(entry) = state.assignments.get_mut(handle)
            && entry.outcome.is_none()
        {
            entry.reviews.clear();
            entry.state = match outcome.status {
                acpc_protocol::orchestration::AssignmentOutcomeStatus::Done => {
                    AssignmentLifecycle::Done
                }
                acpc_protocol::orchestration::AssignmentOutcomeStatus::Failed => {
                    AssignmentLifecycle::Failed
                }
                acpc_protocol::orchestration::AssignmentOutcomeStatus::Cancelled => {
                    AssignmentLifecycle::Cancelled
                }
            };
            entry.outcome = Some(outcome);
            entry.outcome_consumed = outcome_consumed;
        }
        drop(state);
        self.notify_changed();
    }

    pub(crate) async fn continue_assignment(
        &self,
        handle: &str,
        candidate: Option<String>,
        meta: ProjectionMeta,
    ) {
        if let Some(entry) = self.state.lock().await.assignments.get_mut(handle) {
            entry.candidate = candidate;
            entry.meta = meta;
            entry.state = AssignmentLifecycle::Starting;
            entry.reviews.clear();
            entry.follow_up.reopen();
        }
        self.notify_changed();
    }

    pub(crate) async fn close_follow_up(&self, handle: &str) {
        if let Some(entry) = self.state.lock().await.assignments.get(handle) {
            entry.follow_up.close();
        }
    }

    pub(crate) async fn outcome_of(&self, handle: &str) -> SubagentOutcome {
        loop {
            let changed = self.state_changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let outcome = self
                .state
                .lock()
                .await
                .assignments
                .get(handle)
                .and_then(|entry| entry.outcome.clone());
            if let Some(outcome) = outcome {
                return outcome;
            }
            changed.await;
        }
    }

    pub(crate) async fn close_in_background(&self, handle: &str, child: ChildSession) {
        let mut state = self.state.lock().await;
        state.closing_children.retain(|_, task| !task.is_finished());
        state
            .closing_children
            .insert(handle.to_owned(), tokio::spawn(child.shutdown()));
    }

    pub(crate) async fn wait_until_closed(&self, handle: &str) {
        let closing = self.state.lock().await.closing_children.remove(handle);
        if let Some(closing) = closing {
            let _ = closing.await;
        }
    }

    pub(crate) async fn set_assignment_state(&self, handle: &str, lifecycle: AssignmentLifecycle) {
        let changed = {
            let mut state = self.state.lock().await;
            if let Some(entry) = state.assignments.get_mut(handle)
                && entry.live()
            {
                entry.state = lifecycle;
                true
            } else {
                false
            }
        };
        if changed {
            self.notify_changed();
        }
    }

    pub(crate) async fn has_live_assignments(&self) -> bool {
        self.state
            .lock()
            .await
            .assignments
            .values()
            .any(super::AssignmentEntry::live)
    }

    pub(crate) async fn peek_join_state(&self, scope: &str, generation: Uuid) -> Option<JoinState> {
        let state = self.state.lock().await;
        let mut result = JoinState::default();
        for entry in state.assignments.values() {
            if entry.parent_scope != scope || entry.generation != generation {
                continue;
            }
            if entry.live() {
                result.live += 1;
            }
            if entry.state == AssignmentLifecycle::Queued {
                result.queued += 1;
            }
            result.reviews += entry.reviews.len();
            result.review_revisions.extend(
                entry
                    .reviews
                    .values()
                    .map(|review| (review.ticket.clone(), review.revision)),
            );
            if !entry.outcome_consumed && entry.outcome.is_some() {
                result.outcomes += 1;
            }
        }
        if result.live == 0 && result.reviews == 0 && result.outcomes == 0 {
            return None;
        }
        Some(result)
    }

    pub(crate) async fn take_join_snapshot(&self, scope: &str, generation: Uuid) -> JoinSnapshot {
        let (store, consumed, snapshot) = self.collect_join_snapshot(scope, generation).await;
        if let Some(store) = store
            && !consumed.is_empty()
            && let Err(error) = store.mark_subagent_outcomes_consumed(&consumed).await
        {
            crate::diagnostics::log_error(
                "orchestration",
                "subagent_outcome_consumed_persist_failed",
                "subagent outcome consumption could not be persisted".to_owned(),
                &crate::diagnostics::LogFields::new().details(serde_json::json!({
                    "error": format!("{error:#}"),
                    "handles": consumed,
                })),
            );
        }
        snapshot
    }

    async fn collect_join_snapshot(
        &self,
        scope: &str,
        generation: Uuid,
    ) -> (Option<LocalEventStore>, Vec<String>, JoinSnapshot) {
        let mut state = self.state.lock().await;
        let store = state
            .active
            .as_ref()
            .map(|active| active.config.store.clone());
        let mut consumed = Vec::new();
        let mut snapshot = JoinSnapshot::default();
        for entry in state.assignments.values_mut() {
            if entry.parent_scope != scope || entry.generation != generation {
                continue;
            }
            if entry.live() {
                snapshot.live.push(entry.descriptor());
            }
            if !entry.outcome_consumed
                && let Some(outcome) = entry.outcome.clone()
            {
                entry.outcome_consumed = true;
                consumed.push(entry.handle.clone());
                snapshot.results.push(outcome);
            }
            snapshot
                .reviews
                .extend(entry.reviews.values().map(AssignmentReview::view));
        }
        (store, consumed, snapshot)
    }
}
