use tokio_util::sync::CancellationToken;

use super::resolve::log_resolved;
use super::{
    ApprovalOpening, DecisionBroker, DecisionState, Event, FormOutcome, PermissionDecision, Uuid,
    Value, decision_reply, push_resolved, reply,
};

impl DecisionBroker {
    pub(crate) async fn clear_grants(&self) {
        self.state.lock().await.grants.clear();
    }

    pub async fn cancel_decision(&self, id: Uuid) -> anyhow::Result<()> {
        self.cancel_matching(|decision, _, _| decision == id).await
    }

    pub(crate) async fn cancel_pending(&self) -> anyhow::Result<()> {
        self.cancel_rerouted(Some(self.scope)).await;
        self.cancel_matching(|_, scope, _| scope == self.scope)
            .await
    }

    pub(crate) async fn cancel_all_pending(&self) -> anyhow::Result<()> {
        self.cancel_rerouted(None).await;
        self.cancel_matching(|_, _, _| true).await
    }

    pub(crate) async fn cancel_rpc_request(&self, rpc_id: &Value) -> anyhow::Result<()> {
        if let Some(router) = self.review_router.clone() {
            let _ = router.cancel_rpc_review(rpc_id).await;
        }
        self.cancel_matching(|_, scope, asked| scope == self.scope && asked == rpc_id)
            .await
    }

    pub(crate) async fn opened_unless_cancelled(
        &self,
        rpc_id: &Value,
        opening: impl Future<Output = anyhow::Result<ApprovalOpening>>,
        cancellation: &CancellationToken,
        refusal: Value,
    ) -> anyhow::Result<ApprovalOpening> {
        let given_up = async {
            cancellation.cancelled().await;
            self.store.wait_for_storage_problem().await;
        };
        tokio::select! {
            biased;
            opening = opening => opening,
            () = given_up => {
                let rpc_key = serde_json::to_string(rpc_id).unwrap_or_default();
                let mut state = self.state.lock().await;
                state.opening_rpc.remove(&(self.scope, rpc_key));
                Ok(ApprovalOpening::Reply(refusal))
            }
        }
    }

    async fn cancel_rerouted(&self, scope: Option<Uuid>) {
        let rerouted = {
            let mut state = self.state.lock().await;
            state
                .rerouted
                .retain(|_, rerouted| !rerouted.task.is_finished());
            state
                .rerouted
                .extract_if(.., |_, rerouted| {
                    scope.is_none_or(|scope| rerouted.scope == scope)
                })
                .map(|(_, rerouted)| rerouted)
                .collect::<Vec<_>>()
        };
        for pending in &rerouted {
            pending.cancellation.cancel();
        }
        for pending in rerouted {
            let _ = pending.task.await;
        }
    }

    async fn cancel_matching(
        &self,
        matches: impl Fn(Uuid, Uuid, &Value) -> bool,
    ) -> anyhow::Result<()> {
        let events = {
            let mut state = self.state.lock().await;
            let mut events = cancel_permissions(&mut state, &matches);
            events.extend(cancel_forms(&mut state, &matches));
            events
        };
        if events.is_empty() {
            return Ok(());
        }
        let written = self
            .store
            .start_append(self.logical_session_id, events)
            .await?;
        let notifications = self.notifications.clone();
        tokio::spawn(async move {
            for event in written.await.iter().flat_map(|events| events.iter()) {
                let _ = notifications.send(event.clone());
            }
        });
        Ok(())
    }
}

fn cancel_permissions(
    state: &mut DecisionState,
    matches: &impl Fn(Uuid, Uuid, &Value) -> bool,
) -> Vec<Event> {
    let resolving = &state.resolving;
    let cancelled: Vec<_> = state
        .pending
        .extract_if(.., |id, pending| {
            !resolving.contains(id) && matches(*id, pending.scope, &pending.rpc_id)
        })
        .collect();
    cancelled
        .into_iter()
        .map(|(id, pending)| {
            push_resolved(state, id);
            log_resolved(&pending, PermissionDecision::Cancel);
            let _ = pending.response.send(reply(&pending.rpc_id, None));
            Event::PermissionResolved {
                decision_id: id,
                decision: PermissionDecision::Cancel,
                answered_by_user: false,
            }
        })
        .collect()
}

fn cancel_forms(
    state: &mut DecisionState,
    matches: &impl Fn(Uuid, Uuid, &Value) -> bool,
) -> Vec<Event> {
    let resolving = &state.resolving;
    let cancelled: Vec<_> = state
        .forms
        .extract_if(.., |id, pending| {
            !resolving.contains(id) && matches(*id, pending.scope, &pending.rpc_id)
        })
        .collect();
    cancelled
        .into_iter()
        .map(|(id, pending)| {
            push_resolved(state, id);
            let reply = decision_reply(&pending.rpc_id, "cancel", None);
            let _ = pending.response.send(reply);
            Event::ElicitationResolved {
                decision_id: id,
                outcome: FormOutcome::Cancelled,
                answers: None,
            }
        })
        .collect()
}
