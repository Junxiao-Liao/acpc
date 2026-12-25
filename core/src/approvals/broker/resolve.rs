use super::{
    DecisionAcknowledgment, DecisionBroker, Event, FormDecision, FormOutcome, GRANT_LIMIT,
    PermissionDecision, Uuid, decision_reply, push_resolved, reply,
};

impl DecisionBroker {
    pub async fn resolve(
        &self,
        id: Uuid,
        decision: PermissionDecision,
    ) -> anyhow::Result<DecisionAcknowledgment> {
        self.resolve_permission(id, decision, true).await
    }

    pub(super) async fn resolve_without_user(
        &self,
        id: Uuid,
        decision: PermissionDecision,
    ) -> anyhow::Result<DecisionAcknowledgment> {
        self.resolve_permission(id, decision, false).await
    }

    async fn resolve_permission(
        &self,
        id: Uuid,
        decision: PermissionDecision,
        answered_by_user: bool,
    ) -> anyhow::Result<DecisionAcknowledgment> {
        let (option, grant) = {
            let mut state = self.state.lock().await;
            if state.resolved.contains(&id) || state.resolving.contains(&id) {
                return Ok(DecisionAcknowledgment::AlreadyResolved);
            }
            let Some(pending) = state.pending.get(&id) else {
                return Ok(DecisionAcknowledgment::Unknown);
            };
            let prepared = match decision {
                PermissionDecision::Approve => {
                    let option = pending
                        .allow_once
                        .clone()
                        .or_else(|| pending.allow_always.clone());
                    let Some(option) = option else {
                        return Ok(DecisionAcknowledgment::Invalid);
                    };
                    (Some(option), None)
                }
                PermissionDecision::AlwaysThisSession => {
                    let option = pending
                        .allow_always
                        .clone()
                        .or_else(|| pending.allow_once.clone());
                    let (Some(option), Some(grant)) = (option, pending.grant.clone()) else {
                        return Ok(DecisionAcknowledgment::Invalid);
                    };
                    if state.grants.len() >= GRANT_LIMIT {
                        return Ok(DecisionAcknowledgment::Invalid);
                    }
                    (Some(option), Some(grant))
                }
                PermissionDecision::Deny => (pending.reject_once.clone(), None),
                PermissionDecision::Cancel => (None, None),
            };
            state.resolving.insert(id);
            prepared
        };
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::PermissionResolved {
                    decision_id: id,
                    decision,
                    answered_by_user,
                },
            )
            .await;
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.state.lock().await.resolving.remove(&id);
                return Err(error);
            }
        };
        let mut state = self.state.lock().await;
        state.resolving.remove(&id);
        let Some(pending) = state.pending.remove(&id) else {
            return Ok(DecisionAcknowledgment::AlreadyResolved);
        };
        let also_allowed = grant.map_or_default(|grant| state.add_grant(grant));
        push_resolved(&mut state, id);
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "approvals",
            "permission_resolved",
            format!(
                "permission '{}' resolved as {:?}",
                pending.card.title, decision
            ),
            &crate::diagnostics::LogFields::new().details(serde_json::json!({
                "decision_id": id.to_string(),
                "decision": format!("{decision:?}"),
                "title": pending.card.title,
                "scope": pending.scope.to_string(),
            })),
        );
        let _ = self.notifications.send(event);
        let _ = pending
            .response
            .send(reply(&pending.rpc_id, option.as_deref()));
        drop(state);
        for id in also_allowed {
            Box::pin(self.resolve(id, PermissionDecision::Approve)).await?;
        }
        Ok(DecisionAcknowledgment::Resolved)
    }

    pub async fn resolve_form(
        &self,
        id: Uuid,
        decision: FormDecision,
    ) -> anyhow::Result<DecisionAcknowledgment> {
        let (outcome, action, content, answer_notes) = {
            let mut state = self.state.lock().await;
            if state.resolved.contains(&id) || state.resolving.contains(&id) {
                return Ok(DecisionAcknowledgment::AlreadyResolved);
            }
            let Some(pending) = state.forms.get(&id) else {
                return Ok(DecisionAcknowledgment::Unknown);
            };
            let prepared = match decision {
                FormDecision::Accept { content, notes } => {
                    if !pending.schema.valid_content(&content) {
                        return Ok(DecisionAcknowledgment::Invalid);
                    }
                    (FormOutcome::Accepted, "accept", Some(content), notes)
                }
                FormDecision::Decline => (FormOutcome::Declined, "decline", None, None),
                FormDecision::Cancel => (FormOutcome::Cancelled, "cancel", None, None),
            };
            state.resolving.insert(id);
            prepared
        };
        let stored_content = content.clone();
        let answers = match (outcome, stored_content.as_ref()) {
            (FormOutcome::Accepted, Some(content)) => {
                let schema = self.state.lock().await.forms.get(&id).map(|pending| {
                    pending
                        .schema
                        .answer_summaries(content, answer_notes.as_deref())
                });
                schema.filter(|summaries| !summaries.is_empty())
            }
            _ => None,
        };
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::ElicitationResolved {
                    decision_id: id,
                    outcome,
                    answers,
                },
            )
            .await;
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.state.lock().await.resolving.remove(&id);
                return Err(error);
            }
        };
        let mut state = self.state.lock().await;
        state.resolving.remove(&id);
        let Some(pending) = state.forms.remove(&id) else {
            return Ok(DecisionAcknowledgment::AlreadyResolved);
        };
        push_resolved(&mut state, id);
        let _ = self.notifications.send(event);
        let _ = pending
            .response
            .send(decision_reply(&pending.rpc_id, action, content));
        Ok(DecisionAcknowledgment::Resolved)
    }
}
