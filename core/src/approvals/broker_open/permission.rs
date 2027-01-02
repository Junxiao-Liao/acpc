use super::{
    ApprovalOpening, ApprovalPolicy, DecisionBroker, DecisionState, Event, LEAD_ACTOR,
    PENDING_LIMIT, PERMISSION_NOT_SHOWN, PendingDecision, PermissionDecision, PermissionRequest,
    RoutedPermissionReview, SessionGrantKey, TOO_MANY_OPEN_QUESTIONS, Uuid, Value, bounded_detail,
    duplicate_rpc, log_broker_event, next_sequence, oneshot, parse_request, push_resolved, reply,
    requested_title, t, too_many_open_questions,
};

pub(super) struct PreparedPermission {
    pub(super) request: PermissionRequest,
    pub(super) rpc_key: String,
}

pub(super) fn prepare_permission_open(
    broker: &DecisionBroker,
    state: &mut DecisionState,
    rpc_id: &Value,
    params: &Value,
    version: acpc_protocol::negotiation::Version,
) -> Result<PreparedPermission, ApprovalOpening> {
    let rpc_key = serde_json::to_string(rpc_id).unwrap_or_default();
    if duplicate_rpc(state, rpc_id, broker.scope)
        || state.opening_rpc.contains(&(broker.scope, rpc_key.clone()))
    {
        return Err(ApprovalOpening::Ignored);
    }
    let Some(mut request) = parse_request(rpc_id.clone(), params, version) else {
        log_broker_event(
            "permission_parse_rejected",
            "harness permission request could not be parsed and was auto-cancelled",
            serde_json::json!({"params": crate::diagnostics::redact_json_value(params)}),
        );
        return Err(ApprovalOpening::NotShown {
            reply: reply(rpc_id, None),
            notice: t!(
                PERMISSION_NOT_SHOWN,
                title = requested_title(params, version)
            )
            .into_owned(),
        });
    };
    if broker.may_offer_web_for_research(state) {
        request.offer_web_for_research();
    }
    if let Some(origin) = &broker.origin {
        request.card.origin = Some(origin.clone());
    } else if broker.scope != broker.logical_session_id {
        request.card.origin = Some(broker.scope.to_string());
    }
    if too_many_open_questions(state) {
        log_broker_event(
            "pending_limit_cancel",
            "permission request auto-cancelled because the pending approval limit is full",
            serde_json::json!({"pending_limit": PENDING_LIMIT}),
        );
        return Err(ApprovalOpening::NotShown {
            reply: reply(rpc_id, None),
            notice: t!(TOO_MANY_OPEN_QUESTIONS).into_owned(),
        });
    }
    state.opening_rpc.insert((broker.scope, rpc_key.clone()));
    crate::diagnostics::log(
        crate::diagnostics::LogLevel::Debug,
        "approvals",
        "permission_opened",
        format!("permission request opened: {}", request.card.title),
        &crate::diagnostics::LogFields::new().details(serde_json::json!({
            "decision_id": request.card.decision_id.to_string(),
            "title": request.card.title,
            "policy": format!("{:?}", state.policy),
            "workspace_edit": request.workspace_edit,
        })),
    );
    Ok(PreparedPermission { request, rpc_key })
}

pub(super) struct PermissionCall<'a> {
    pub rpc_id: Value,
    pub rpc_key: String,
    pub params: &'a Value,
    pub version: acpc_protocol::negotiation::Version,
}

impl DecisionBroker {
    fn may_offer_web_for_research(&self, state: &DecisionState) -> bool {
        self.research_run.is_some_and(|run| {
            matches!(
                state.policy,
                ApprovalPolicy::Manual | ApprovalPolicy::AllowEdits
            ) || state
                .grants
                .contains(&(run, SessionGrantKey::PublicWebPages))
        })
    }

    pub(super) fn grant_for(&self, request: &PermissionRequest) -> Option<(Uuid, SessionGrantKey)> {
        let key = request.grant_key.clone()?;
        let scope = match key {
            SessionGrantKey::PublicWebPages => self.research_run?,
            _ => self.scope,
        };
        Some((scope, key))
    }

    pub(super) async fn route_permission_review(
        &self,
        request: &PermissionRequest,
        call: PermissionCall<'_>,
    ) -> anyhow::Result<ApprovalOpening> {
        let PermissionCall {
            rpc_id,
            rpc_key,
            params,
            version,
        } = call;
        let Some(router) = self.review_router.clone() else {
            return Ok(ApprovalOpening::Ignored);
        };
        let actor = request.card.origin.clone().unwrap_or_else(|| {
            if self.scope == self.logical_session_id {
                t!(LEAD_ACTOR).to_string()
            } else {
                self.scope.to_string()
            }
        });
        let routed_title = request.card.title.clone();
        let routed = RoutedPermissionReview {
            rpc_id: rpc_id.clone(),
            scope: self.scope,
            actor,
            title: request.card.title.clone(),
            detail: bounded_detail(params),
            allow_once: request.allow_once.clone(),
            reject_once: request.reject_once.clone(),
            params: params.clone(),
            version,
        };
        let opened = router.open_permission_review(routed).await;
        self.state
            .lock()
            .await
            .opening_rpc
            .remove(&(self.scope, rpc_key));
        match opened {
            Ok(response) => Ok(ApprovalOpening::Pending { response }),
            Err(error) => {
                log_broker_event(
                    "review_router_cancel",
                    format!("permission review routing failed and was auto-cancelled: {error:#}"),
                    serde_json::json!({"title": routed_title}),
                );
                Ok(ApprovalOpening::Reply(reply(&rpc_id, None)))
            }
        }
    }

    pub(super) async fn auto_approve_permission(
        &self,
        request: PermissionRequest,
        rpc_id: Value,
        rpc_key: String,
        grant_matched: bool,
        policy: ApprovalPolicy,
    ) -> anyhow::Result<ApprovalOpening> {
        crate::diagnostics::log(
            crate::diagnostics::LogLevel::Info,
            "approvals",
            "permission_auto_approved",
            format!(
                "permission auto-approved under {:?}: {}",
                policy, request.card.title
            ),
            &crate::diagnostics::LogFields::new().details(serde_json::json!({
                "decision_id": request.card.decision_id.to_string(),
                "title": request.card.title,
                "policy": format!("{:?}", policy),
            })),
        );
        let events = self
            .store
            .append_batch(
                self.logical_session_id,
                vec![
                    Event::PermissionRequested {
                        card: request.card.clone(),
                    },
                    Event::PermissionResolved {
                        decision_id: request.card.decision_id,
                        decision: PermissionDecision::Approve,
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
        state.opening_rpc.remove(&(self.scope, rpc_key));
        push_resolved(&mut state, request.card.decision_id);
        for event in events {
            let _ = self.notifications.send(event);
        }
        let option = if grant_matched {
            request
                .allow_always
                .as_deref()
                .or(request.allow_once.as_deref())
        } else {
            request
                .allow_once
                .as_deref()
                .or(request.allow_always.as_deref())
        };
        Ok(ApprovalOpening::Reply(reply(&rpc_id, option)))
    }

    pub(super) async fn queue_permission_request(
        &self,
        request: PermissionRequest,
        params: &Value,
        version: acpc_protocol::negotiation::Version,
        rpc_key: String,
    ) -> anyhow::Result<ApprovalOpening> {
        let announcement = self.announce_request();
        let event = self
            .store
            .append(
                self.logical_session_id,
                Event::PermissionRequested {
                    card: request.card.clone(),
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
                    .remove(&(self.scope, rpc_key));
                return Err(error);
            }
        };
        let decision_id = request.card.decision_id;
        let grant = self.grant_for(&request);
        let (sender, response) = oneshot::channel();
        let granted_meanwhile = {
            let mut state = self.state.lock().await;
            state.opening_rpc.remove(&(self.scope, rpc_key));
            let sequence = next_sequence(&mut state);
            let granted_meanwhile = grant
                .as_ref()
                .is_some_and(|grant| state.grants.contains(grant));
            state.pending.insert(
                decision_id,
                PendingDecision {
                    scope: self.scope,
                    rpc_id: request.rpc_id,
                    card: request.card,
                    allow_once: request.allow_once,
                    reject_once: request.reject_once,
                    allow_always: request.allow_always,
                    grant,
                    workspace_edit: request.workspace_edit,
                    native_auto: self.native_auto(),
                    response: sender,
                    sequence,
                    params: params.clone(),
                    version,
                    router: self.review_router.clone(),
                },
            );
            granted_meanwhile
        };
        drop(announcement);
        let _ = self.notifications.send(event);
        if granted_meanwhile {
            Box::pin(self.resolve(decision_id, PermissionDecision::Approve)).await?;
        }
        Ok(ApprovalOpening::Pending { response })
    }
}
