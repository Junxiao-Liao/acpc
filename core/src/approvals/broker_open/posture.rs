use super::{
    ApprovalOpening, DecisionBroker, DecisionState, Event, PermissionDecision, PermissionRequest,
    Value, push_resolved,
};

impl DecisionBroker {
    pub(super) async fn deny_under_posture(
        &self,
        state: tokio::sync::MutexGuard<'_, DecisionState>,
        request: PermissionRequest,
        rpc_id: Value,
        rpc_key: String,
        reason: String,
    ) -> anyhow::Result<ApprovalOpening> {
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "approvals",
            "posture_denied",
            format!(
                "permission denied by headless posture: {}",
                request.card.title
            ),
            &crate::diagnostics::LogFields::new().details(serde_json::json!({
                "decision_id": request.card.decision_id.to_string(),
                "title": request.card.title,
                "reason": reason,
            })),
        );
        drop(state);
        let decision_id = request.card.decision_id;
        let reject = request.reject_once.clone();
        let events = self
            .store
            .append_batch(
                self.logical_session_id,
                vec![
                    Event::PermissionRequested {
                        card: request.card.clone(),
                    },
                    Event::PermissionResolved {
                        decision_id,
                        decision: PermissionDecision::Deny,
                        answered_by_user: false,
                    },
                ],
            )
            .await;
        let events = match events {
            Ok(events) => events,
            Err(error) => {
                self.state
                    .lock()
                    .await
                    .opening_rpc
                    .remove(&(self.scope, rpc_key));
                return Err(error);
            }
        };
        let mut state = self.state.lock().await;
        push_resolved(&mut state, decision_id);
        drop(state);
        for event in events {
            let _ = self.notifications.send(event);
        }
        let mut response = match reject.as_deref() {
            Some(option) => serde_json::json!({"outcome":{"outcome":"selected","optionId":option}}),
            None => serde_json::json!({"outcome":{"outcome":"cancelled"}}),
        };
        if let Some(map) = response.as_object_mut() {
            map.insert("_meta".to_owned(), serde_json::json!({"reason": reason}));
        }
        Ok(ApprovalOpening::Reply(acpc_protocol::rpc::result(
            &rpc_id, &response,
        )))
    }
}
