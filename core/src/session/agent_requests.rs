use super::cancel::wait_for_decision;
use super::turn::{AgentRequest, TurnContext, TurnIo, TurnRuntime};
use super::{
    ApprovalOpening, Session, UNSUPPORTED_CLIENT_RPC, Value, cancel_reply,
    delegation_permission_reply, invalid_params, parse_form, permission_reply,
    redacted_delegation_params, reject_agent_request, session_notice, t,
    unattended_permission_reply,
};
use crate::orchestration::assignment::WorkingTurn;

impl Session {
    pub(super) async fn handle_agent_request<F>(
        &mut self,
        request: AgentRequest,
        context: &TurnContext<'_>,
        runtime: &mut TurnRuntime,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<()>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        let AgentRequest { id, method, params } = request;
        let in_scope =
            params.get("sessionId").and_then(Value::as_str) == Some(self.native_id.as_str());
        if method == "elicitation/create" {
            return self
                .handle_elicitation(id, params, context, runtime, io)
                .await;
        }
        if method == "session/request_permission" && in_scope && !runtime.cancel_requested {
            let params = runtime.announced_tools.complete(params);
            if let Some(reply) = delegation_permission_reply(
                self.delegation.as_ref(),
                self.negotiated.version,
                &id,
                &params,
            ) {
                runtime.prompt_evidence = true;
                self.peer.send(reply).await?;
                return Ok(());
            }
            if let Some(broker) = context.broker {
                runtime.prompt_evidence = true;
                let redacted_params = redacted_delegation_params(self.delegation.as_ref(), &params);
                let version = self.negotiated.version;
                let opening = broker
                    .opened_unless_cancelled(
                        &id,
                        Box::pin(broker.open_request(id.clone(), &redacted_params, version)),
                        context.cancellation,
                        permission_reply(&id, None),
                    )
                    .await?;
                return self.follow_opening(opening, runtime, io).await;
            }
            if let Some(unattended) = context.unattended_permission {
                runtime.prompt_evidence = true;
                let reply =
                    unattended_permission_reply(unattended, self.negotiated.version, &id, &params);
                self.peer.send(reply).await?;
                return Ok(());
            }
        }
        if method != "session/request_permission" {
            let notice = t!(UNSUPPORTED_CLIENT_RPC, method = method.as_str());
            let _ = (io.on_update)(session_notice(notice)).await;
        }
        reject_agent_request(&self.peer, id, &method).await?;
        Ok(())
    }

    async fn handle_elicitation<F>(
        &mut self,
        id: Value,
        params: Value,
        context: &TurnContext<'_>,
        runtime: &mut TurnRuntime,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<()>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        if !self.forms {
            reject_agent_request(&self.peer, id, "elicitation/create").await?;
        } else if let Some(reply) = crate::session_delegation::mcp_approval_elicitation_reply(
            self.delegation.as_ref(),
            &id,
            &params,
        ) {
            runtime.prompt_evidence = true;
            self.peer.send(reply).await?;
        } else if let (Some(broker), false) = (context.broker, runtime.cancel_requested) {
            let redacted_params = redacted_delegation_params(self.delegation.as_ref(), &params);
            let opening = broker
                .opened_unless_cancelled(
                    &id,
                    Box::pin(broker.open_form(id.clone(), &redacted_params, &self.native_id)),
                    context.cancellation,
                    cancel_reply(&id),
                )
                .await?;
            self.follow_opening(opening, runtime, io).await?;
        } else if parse_form(&params, &self.native_id).is_ok() {
            self.peer.send(cancel_reply(&id)).await?;
        } else {
            self.peer.send(invalid_params(&id)).await?;
        }
        Ok(())
    }

    async fn follow_opening<F>(
        &mut self,
        opening: ApprovalOpening,
        runtime: &mut TurnRuntime,
        io: &mut TurnIo<'_, F>,
    ) -> anyhow::Result<()>
    where
        F: AsyncFnMut(Value) -> anyhow::Result<()>,
    {
        match opening {
            ApprovalOpening::Reply(reply) => self.peer.send(reply).await?,
            ApprovalOpening::Pending { response } => {
                runtime.prompt_evidence = true;
                let turn = self
                    .working_turn
                    .as_ref()
                    .map(WorkingTurn::wait_for_decision);
                io.pending_replies
                    .push(Box::pin(wait_for_decision(response, turn)));
            }
            ApprovalOpening::NotShown { reply, notice } => {
                self.peer.send(reply).await?;
                if runtime.refusals_told.insert(notice.clone()) {
                    (io.on_update)(session_notice(notice)).await?;
                }
            }
            ApprovalOpening::Ignored => {}
        }
        Ok(())
    }
}
