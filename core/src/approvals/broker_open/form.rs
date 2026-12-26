use super::{
    ApprovalOpening, DecisionBroker, DecisionState, ElicitationCard, Event, LEAD_ACTOR,
    PENDING_LIMIT, PendingForm, QUESTION_NOT_SHOWN, RoutedFormReview, TOO_MANY_OPEN_QUESTIONS,
    Uuid, Value, bounded_text, cancel_reply, cancel_reply_with_reason, duplicate_rpc, form_title,
    invalid_params, log_broker_event, next_sequence, oneshot, parse_form, t,
    too_many_open_questions,
};
use crate::approvals::elicitation_form::ValidatedForm;

pub(super) struct PreparedForm {
    pub(super) schema: ValidatedForm,
    pub(super) card: ElicitationCard,
    pub(super) rpc_key: String,
}

pub(super) enum FormPreparation {
    Ready(PreparedForm),
    Opening(ApprovalOpening),
}

pub(super) fn prepare_form_open(
    broker: &DecisionBroker,
    state: &mut DecisionState,
    rpc_id: &Value,
    params: &Value,
    native_id: &str,
) -> FormPreparation {
    let rpc_key = serde_json::to_string(rpc_id).unwrap_or_default();
    if duplicate_rpc(state, rpc_id, broker.scope)
        || state.opening_rpc.contains(&(broker.scope, rpc_key.clone()))
    {
        return FormPreparation::Opening(ApprovalOpening::Ignored);
    }
    let Ok(schema) = parse_form(params, native_id) else {
        log_broker_event(
            "form_parse_rejected",
            "harness elicitation form could not be parsed and was rejected",
            serde_json::json!({"params": crate::diagnostics::redact_json_value(params)}),
        );
        let reply = invalid_params(rpc_id);
        return FormPreparation::Opening(match form_title(params, native_id) {
            Some(title) => ApprovalOpening::NotShown {
                reply,
                notice: t!(QUESTION_NOT_SHOWN, title = title).into_owned(),
            },
            None => ApprovalOpening::Reply(reply),
        });
    };
    if too_many_open_questions(state) {
        log_broker_event(
            "pending_limit_cancel",
            "elicitation form auto-cancelled because the pending approval limit is full",
            serde_json::json!({"pending_limit": PENDING_LIMIT}),
        );
        return FormPreparation::Opening(ApprovalOpening::NotShown {
            reply: cancel_reply(rpc_id),
            notice: t!(TOO_MANY_OPEN_QUESTIONS).into_owned(),
        });
    }
    state.opening_rpc.insert((broker.scope, rpc_key.clone()));
    let card = ElicitationCard {
        decision_id: Uuid::new_v4(),
        message: schema.message.clone(),
    };
    FormPreparation::Ready(PreparedForm {
        schema,
        card,
        rpc_key,
    })
}

impl DecisionBroker {
    pub(super) async fn route_form_review(
        &self,
        state: tokio::sync::MutexGuard<'_, DecisionState>,
        prepared: PreparedForm,
        rpc_id: Value,
        params: &Value,
        native_id: &str,
    ) -> anyhow::Result<ApprovalOpening> {
        let Some(router) = self.review_router.clone() else {
            return Ok(ApprovalOpening::Ignored);
        };
        let actor = self.origin.clone().unwrap_or_else(|| {
            if self.scope == self.logical_session_id {
                t!(LEAD_ACTOR).to_string()
            } else {
                self.scope.to_string()
            }
        });
        let schema_message = prepared.schema.message.clone();
        let view = prepared.schema.view(prepared.card.clone());
        let detail =
            serde_json::to_string(&view).unwrap_or_else(|_| prepared.schema.message.clone());
        let routed = RoutedFormReview {
            rpc_id: rpc_id.clone(),
            scope: self.scope,
            actor,
            title: prepared.schema.message.clone(),
            detail: bounded_text(&detail, 4096),
            schema: prepared.schema,
            params: params.clone(),
            native_id: native_id.to_owned(),
        };
        drop(state);
        let opened = router.open_form_review(routed).await;
        self.state
            .lock()
            .await
            .opening_rpc
            .remove(&(self.scope, prepared.rpc_key));
        match opened {
            Ok(response) => Ok(ApprovalOpening::Pending { response }),
            Err(error) => {
                log_broker_event(
                    "review_router_cancel",
                    format!("form review routing failed and was auto-cancelled: {error:#}"),
                    serde_json::json!({"title": schema_message}),
                );
                Ok(ApprovalOpening::Reply(cancel_reply(&rpc_id)))
            }
        }
    }

    pub(super) async fn deny_headless_form(
        &self,
        card: ElicitationCard,
        rpc_id: Value,
        rpc_key: String,
    ) -> anyhow::Result<ApprovalOpening> {
        self.state
            .lock()
            .await
            .opening_rpc
            .remove(&(self.scope, rpc_key));
        let denial = crate::approvals::posture::headless_form_denied();
        log_broker_event(
            "headless_form_cancel",
            denial.clone(),
            serde_json::json!({"title": card.message}),
        );
        let decision_id = card.decision_id;
        let events = self
            .store
            .append_batch(
                self.logical_session_id,
                vec![
                    Event::ElicitationRequested { card },
                    Event::ElicitationResolved {
                        decision_id,
                        outcome: acpc_protocol::elicitation::FormOutcome::Cancelled,
                        answers: None,
                    },
                ],
            )
            .await?;
        for event in events {
            let _ = self.notifications.send(event);
        }
        Ok(ApprovalOpening::Reply(cancel_reply_with_reason(
            &rpc_id, &denial,
        )))
    }

    pub(super) async fn queue_form(
        &self,
        prepared: PreparedForm,
        rpc_id: Value,
    ) -> anyhow::Result<ApprovalOpening> {
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::ElicitationRequested {
                    card: prepared.card.clone(),
                },
            )
            .await;
        let event = match event {
            Ok(event) => event,
            Err(error) => {
                self.state
                    .lock()
                    .await
                    .opening_rpc
                    .remove(&(self.scope, prepared.rpc_key));
                return Err(error);
            }
        };
        let decision_id = prepared.card.decision_id;
        let (sender, response) = oneshot::channel();
        let mut state = self.state.lock().await;
        state.opening_rpc.remove(&(self.scope, prepared.rpc_key));
        let sequence = next_sequence(&mut state);
        state.forms.insert(
            decision_id,
            PendingForm {
                scope: self.scope,
                rpc_id,
                card: prepared.card,
                schema: prepared.schema,
                response: sender,
                sequence,
            },
        );
        let _ = self.notifications.send(event);
        Ok(ApprovalOpening::Pending { response })
    }
}
