use super::{DecisionBroker, FormDecision, PermissionDecision, Uuid, Value};

impl DecisionBroker {
    pub(crate) async fn clear_grants(&self) {
        self.state.lock().await.grants.clear();
    }

    pub(crate) async fn cancel_decision(&self, id: Uuid) -> anyhow::Result<()> {
        let form = self.state.lock().await.forms.contains_key(&id);
        if form {
            self.resolve_form(id, FormDecision::Cancel).await?;
        } else {
            self.resolve_without_user(id, PermissionDecision::Cancel)
                .await?;
        }
        Ok(())
    }

    pub(crate) async fn cancel_pending(&self) -> anyhow::Result<()> {
        self.cancel_pending_matching(Some(self.scope)).await
    }

    pub(crate) async fn cancel_all_pending(&self) -> anyhow::Result<()> {
        self.cancel_pending_matching(None).await
    }

    async fn cancel_pending_matching(&self, scope: Option<Uuid>) -> anyhow::Result<()> {
        let (permissions, forms, rerouted) = {
            let mut state = self.state.lock().await;
            state
                .rerouted
                .retain(|_, rerouted| !rerouted.task.is_finished());
            let matches = |s: Uuid| scope.is_none_or(|target| s == target);
            let rerouted_ids = state
                .rerouted
                .iter()
                .filter(|(_, pending)| matches(pending.scope))
                .map(|(id, _)| *id)
                .collect::<Vec<_>>();
            let rerouted = rerouted_ids
                .into_iter()
                .filter_map(|id| state.rerouted.remove(&id))
                .collect::<Vec<_>>();
            (
                state
                    .pending
                    .iter()
                    .filter(|(_, p)| matches(p.scope))
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>(),
                state
                    .forms
                    .iter()
                    .filter(|(_, p)| matches(p.scope))
                    .map(|(id, _)| *id)
                    .collect::<Vec<_>>(),
                rerouted,
            )
        };
        for pending in &rerouted {
            pending.cancellation.cancel();
        }
        let mut result = Ok(());
        for id in permissions {
            if let Err(error) = self
                .resolve_without_user(id, PermissionDecision::Cancel)
                .await
                && result.is_ok()
            {
                result = Err(error);
            }
        }
        for id in forms {
            if let Err(error) = self.resolve_form(id, FormDecision::Cancel).await
                && result.is_ok()
            {
                result = Err(error);
            }
        }
        for pending in rerouted {
            let _ = pending.task.await;
        }
        result
    }

    pub(crate) async fn cancel_rpc_request(&self, rpc_id: &Value) -> anyhow::Result<()> {
        if let Some(router) = self.review_router.clone() {
            let _ = router.cancel_rpc_review(rpc_id).await;
        }
        let id = {
            let state = self.state.lock().await;
            state
                .pending
                .iter()
                .find(|(_, p)| p.scope == self.scope && p.rpc_id == *rpc_id)
                .map(|(id, _)| *id)
                .or_else(|| {
                    state
                        .forms
                        .iter()
                        .find(|(_, p)| p.scope == self.scope && p.rpc_id == *rpc_id)
                        .map(|(id, _)| *id)
                })
        };
        if let Some(id) = id {
            self.cancel_decision(id).await?;
        }
        Ok(())
    }
}
