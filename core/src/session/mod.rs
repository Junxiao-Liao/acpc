use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use acpc_protocol::approval_mode::ApprovalPolicy;
use acpc_protocol::capabilities::SessionControls;
use acpc_protocol::negotiation::{Negotiated, Version};
use acpc_protocol::rpc::{self, RpcMessage};
use anyhow::ensure;
use futures_util::stream::{FuturesUnordered, StreamExt};
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::{mpsc, oneshot};
use tokio::time::{Instant, sleep_until, timeout, timeout_at};
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::approvals::DecisionBroker;
use crate::approvals::broker::ApprovalOpening;
use crate::approvals::elicitation_request::{cancel_reply, form_title, invalid_params, parse_form};
use crate::approvals::permission_request::{reply as permission_reply, requested_title};
use crate::failure::Failure;
use crate::handoff::HandoffSummary;
use crate::orchestration::assignment::WorkingTurn;
use crate::orchestration::control::{SessionDelegation, SubagentControl};
use crate::orchestration::usage_update::{ContextUsage, UsagePatch};
use crate::peer::{Peer, Received, reject_agent_request};
use crate::session_delegation::{
    delegation_permission_reply, redacted_delegation_params, unattended_permission_reply,
};
use crate::session_notice::session_notice;
use crate::turn_queue::TurnOutcome;
use strings::{
    AGENT_PROMPT_ERROR, AGENT_REFUSED_PROMPT, AGENT_STOPPED_WITH_ERROR,
    CANCELLED_PROMPT_UNFINISHED, PROMPT_CANCEL_SEND_TIMED_OUT, PROMPT_CANCEL_TIMED_OUT,
    PROMPT_CANCELLED, PROMPT_EMPTY, PROMPT_FAILED, REFUSED_WHILE_IDLE, UNSUPPORTED_CLIENT_RPC,
};

mod strings;

mod additional_directories;
pub(crate) use additional_directories::AdditionalDirectories;
mod agent_requests;
mod announced_tools;
mod cancel;
mod opening_notices;
use opening_notices::OpeningNotices;
mod prompt;
pub(crate) use prompt::SteeringChannels;
mod saved_choices;
pub use saved_choices::SavedLeadChoices;
mod steer;
mod turn;
pub(crate) use turn::{failure_notice, is_prompt_evidence};
mod updates;
use updates::own_session_update;

const STEER_RESPONSE_TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum UnattendedPermission {
    AllowReadOnly,
    RejectAll,
}

#[derive(Debug)]
pub(crate) enum SteerOutcome {
    Accepted(String),
    Idle(String),
    Rejected(String),
}

pub(crate) struct PromptSteering {
    pub(crate) requests: mpsc::UnboundedReceiver<String>,
    pub(crate) outcomes: mpsc::UnboundedSender<SteerOutcome>,
}

impl PromptSteering {
    pub(crate) fn new(
        requests: mpsc::UnboundedReceiver<String>,
        outcomes: mpsc::UnboundedSender<SteerOutcome>,
    ) -> Self {
        Self { requests, outcomes }
    }
}

pub(crate) struct ChosenMode {
    pub(crate) in_effect: String,
    pub(crate) policy: ApprovalPolicy,
}

pub struct Session {
    pub(crate) peer: Peer,
    pub negotiated: Negotiated,
    pub native_id: String,
    pub(crate) scope: Uuid,
    forms: bool,
    pub(crate) controls: SessionControls,
    pub(crate) delegation: Option<SessionDelegation>,
    pub(crate) chosen_mode: Option<ChosenMode>,
    first_prompt_note: Option<&'static str>,
    pub(crate) working_turn: Option<Arc<WorkingTurn>>,
    opening_notices: OpeningNotices,
    pub(crate) last_context_usage: Option<ContextUsage>,
    pub(crate) summary: Option<HandoffSummary>,
}

impl Session {
    pub(crate) fn new(peer: Peer, negotiated: Negotiated, native_id: String, forms: bool) -> Self {
        let controls = SessionControls {
            takes_input_during_turn: negotiated.capabilities.supports_mid_turn_input(),
            ..SessionControls::default()
        };
        Self {
            peer,
            negotiated,
            native_id,
            scope: Uuid::new_v4(),
            forms,
            controls,
            delegation: None,
            chosen_mode: None,
            first_prompt_note: None,
            working_turn: None,
            opening_notices: OpeningNotices::default(),
            last_context_usage: None,
            summary: None,
        }
    }

    pub(crate) fn with_first_prompt_note(mut self, note: Option<&'static str>) -> Self {
        self.first_prompt_note = note;
        self
    }

    pub(crate) fn with_controls(mut self, response: &Value) -> Self {
        self.controls.apply_session_response(response);
        self
    }

    pub(crate) fn with_control_updates(mut self, updates: &[Value]) -> Self {
        for update in updates {
            self.controls.apply_session_update(update);
        }
        self
    }

    pub fn controls(&self) -> &SessionControls {
        &self.controls
    }

    pub fn uses_forms(&self) -> bool {
        self.forms
    }

    pub fn mode_in_effect(&self) -> Option<&str> {
        self.chosen_mode
            .as_ref()
            .map(|chosen| chosen.in_effect.as_str())
            .or_else(|| self.controls.current_mode())
    }

    pub(crate) fn supports_compact(&self) -> bool {
        self.controls
            .commands
            .iter()
            .any(|command| command.name.trim_start_matches('/') == "compact")
    }

    pub(crate) fn follow_update(&mut self, update: &Value) {
        if let Some(usage) = UsagePatch::parse(update, self.negotiated.version) {
            self.last_context_usage = Some(usage.context);
        }
        let before = self.controls.current_mode().map(str::to_owned);
        self.controls.apply_session_update(update);
        if let Some(entered) = self.controls.current_mode()
            && before.as_deref() != Some(entered)
            && let Some(chosen) = self.chosen_mode.as_mut()
        {
            entered.clone_into(&mut chosen.in_effect);
        }
    }

    pub fn offer_only(&mut self, models: BTreeSet<String>) {
        self.controls.offer_only(models);
    }

    pub(crate) fn with_offered_models(&mut self, update: Value) -> Value {
        let lists_models =
            update.get("sessionUpdate").and_then(Value::as_str) == Some("config_option_update");
        if self.controls.offered_models.is_none() || !lists_models {
            return update;
        }
        self.follow_update(&update);
        self.controls.to_update()
    }

    pub(crate) fn with_delegation(mut self, delegation: Option<SessionDelegation>) -> Self {
        self.delegation = delegation;
        self
    }

    pub(crate) fn detach_delegation(&mut self) {
        self.delegation = None;
    }

    pub async fn receive_idle_update(&mut self) -> anyhow::Result<Option<Value>> {
        let message = match self.peer.receive().await? {
            Received::Rpc(message) => message,
            Received::Notice(notice) => return Ok(Some(session_notice(notice))),
        };
        match message {
            RpcMessage::Notification { method, params } if method == "session/update" => {
                let update = own_session_update(&params, &self.native_id)
                    .map(|update| self.with_offered_models(update));
                if let Some(update) = update.as_ref() {
                    self.follow_update(update);
                }
                Ok(update)
            }
            RpcMessage::Request { id, method, params } => {
                reject_agent_request(&self.peer, id, &method).await?;
                Ok(Some(session_notice(
                    self.refused_while_idle(&method, &params),
                )))
            }
            _ => Ok(None),
        }
    }

    fn refused_while_idle(&self, method: &str, params: &Value) -> String {
        let title = match method {
            "session/request_permission" => Some(requested_title(params, self.negotiated.version)),
            "elicitation/create" => form_title(params, &self.native_id),
            _ => None,
        };
        title
            .map_or_else(
                || t!(UNSUPPORTED_CLIENT_RPC, method = method),
                |title| t!(REFUSED_WHILE_IDLE, title = title),
            )
            .into_owned()
    }

    pub(crate) fn delegation_control(&self) -> Option<SubagentControl> {
        self.delegation
            .as_ref()
            .map(super::orchestration::control::SessionDelegation::control)
    }

    pub(crate) fn unsent_instructions_bytes(&self) -> usize {
        self.delegation
            .as_ref()
            .filter(|delegation| delegation.bootstrap_pending)
            .map_or(0, |delegation| delegation.instructions.len())
    }

    pub async fn shutdown(self) {
        if let Some(control) = self.delegation_control() {
            control.shutdown_children().await;
        }
        self.peer.shutdown().await;
    }
}
