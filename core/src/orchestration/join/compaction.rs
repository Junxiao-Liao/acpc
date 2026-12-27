use std::time::Duration;

use rust_i18n::t;
use serde_json::{Value, json};

use crate::driver_error::{DriverError, classify_driver_error};
use crate::orchestration::concurrency::SignsOfLife;
use crate::orchestration::projection::{
    ProjectionMeta, ProjectionSender, publish, publish_usage, scoped_with_meta,
};
use crate::orchestration::strings::LEAD_CONTEXT_NEARLY_FULL;
use crate::orchestration::usage_update::{ContextUsage, UsagePatch};
use crate::session::Session;
use crate::turn_queue::{Cancellation, TurnOutcome};

const COMPACT_PROMPT: &str = "/compact";
const COMPACTION_LIMIT: Duration = Duration::from_mins(2);

pub(crate) struct CompactionRequest<'a> {
    pub session: &'a mut Session,
    pub sender: &'a ProjectionSender,
    pub scope: &'a str,
    pub cancellation: &'a Cancellation,
    pub signs_of_life: &'a SignsOfLife,
}

pub(crate) async fn compact(request: CompactionRequest<'_>) -> anyhow::Result<bool> {
    let CompactionRequest {
        session,
        sender,
        scope,
        cancellation,
        signs_of_life,
    } = request;
    if !session.supports_compact() || cancellation.is_cancelled() {
        return Ok(false);
    }
    let version = session.negotiated.version;
    let usage_before = session.last_context_usage.take();
    let stop = cancellation.child_token();
    let sender = sender.clone();
    let scope = scope.to_owned();
    let signs_of_life = signs_of_life.clone();
    let outcome = {
        let mut compacting = Box::pin(session.prompt_controlled(
            COMPACT_PROMPT,
            None,
            stop.clone(),
            async move |update: Value| {
                let patch = UsagePatch::parse(&update, version);
                signs_of_life.follow(&update, patch.as_ref().map(|patch| patch.context));
                match patch {
                    Some(patch) => publish_usage(&sender, &scope, patch).await,
                    None => Ok(()),
                }
            },
        ));
        tokio::select! {
            outcome = &mut compacting => outcome,
            _ = tokio::time::sleep(COMPACTION_LIMIT) => {
                stop.cancel();
                compacting.await
            }
        }
    };
    if matches!(outcome, Ok(TurnOutcome::Finished)) {
        return Ok(session
            .last_context_usage
            .is_none_or(ContextUsage::has_room_again));
    }
    session.last_context_usage = session.last_context_usage.or(usage_before);
    match outcome {
        Ok(_) => Ok(false),
        Err(error) if session_is_still_usable(&error) => Ok(false),
        Err(error) => Err(error),
    }
}

fn session_is_still_usable(error: &anyhow::Error) -> bool {
    !matches!(
        classify_driver_error(error),
        None | Some(
            DriverError::TurnTimeout(_)
                | DriverError::HarnessCrashed(_)
                | DriverError::HarnessDisconnected(_)
                | DriverError::ProtocolViolation(_)
        )
    )
}

pub(crate) struct LeadContextRelief<'a> {
    scope: &'a str,
    sender: &'a ProjectionSender,
    gave_up: bool,
}

impl<'a> LeadContextRelief<'a> {
    pub(crate) fn new(scope: &'a str, sender: &'a ProjectionSender) -> Self {
        Self {
            scope,
            sender,
            gave_up: false,
        }
    }

    pub(crate) async fn before_next_prompt(&mut self, lead: &mut Session) -> anyhow::Result<()> {
        let nearly_full = lead
            .last_context_usage
            .is_some_and(ContextUsage::needs_compaction);
        if self.gave_up || !nearly_full {
            return Ok(());
        }
        let compacted = compact(CompactionRequest {
            session: lead,
            sender: self.sender,
            scope: self.scope,
            cancellation: &self.sender.cancellation,
            signs_of_life: &self.sender.signs_of_life,
        })
        .await?;
        if compacted || self.sender.cancellation.is_cancelled() {
            return Ok(());
        }
        self.gave_up = true;
        let notice = json!({
            "sessionUpdate": "notice",
            "severity": "warning",
            "message": t!(LEAD_CONTEXT_NEARLY_FULL),
        });
        let meta = ProjectionMeta::root(self.scope);
        publish(self.sender, scoped_with_meta(self.scope, &meta, notice)).await
    }
}
