use std::path::Path;

use acpc_protocol::events::{Event, OwedContext};
use uuid::Uuid;

use crate::diagnostics::LogFields;
use crate::handoff::HandoffSource;
use crate::handoff::compile::compile_handoff;
use crate::handoff::summary::HandoffSummary;
use crate::local_events::LocalEventStore;
use crate::local_events::conversation_text::LARGEST_PROMPT_BYTES;
use crate::native_connection::NewSession;
use crate::orchestration::open_lead_connection;
use crate::registry::{ActiveOrchestration, Registry};
use crate::session::{SavedLeadChoices, Session};

#[derive(Clone, Copy)]
pub struct SwitchContext<'a> {
    pub store: &'a LocalEventStore,
    pub logical_session_id: Uuid,
    pub registry: &'a Registry,
    pub local_cwd: &'a Path,
}

pub async fn prepare_switch(
    context: SwitchContext<'_>,
    source: HandoffSource<'_>,
    to_harness: &str,
    orchestration_override: Option<ActiveOrchestration>,
) -> anyhow::Result<Session> {
    let orchestration = match orchestration_override {
        Some(active) => Some(active),
        None => context.store.load_settings().await?.active_orchestration(),
    };
    let (session, events) =
        Box::pin(stage_switch(context, source, to_harness, orchestration)).await?;
    record_switch(context.store, context.logical_session_id, session, events).await
}

pub(crate) async fn stage_switch(
    context: SwitchContext<'_>,
    source: HandoffSource<'_>,
    to_harness: &str,
    orchestration: Option<ActiveOrchestration>,
) -> anyhow::Result<(Session, Vec<Event>)> {
    let compile_cwd = source.is_local.then_some(context.local_cwd);
    let started = Box::pin(start_from_history(
        context,
        compile_cwd,
        to_harness,
        orchestration,
    ))
    .await?;
    let compiled = Event::HandoffCompiled {
        from_harness: source.harness_id.to_owned(),
        to_harness: to_harness.to_owned(),
        summarized: false,
    };
    let events = std::iter::once(compiled).chain(started.events).collect();
    Ok((started.session, events))
}

pub(crate) struct StartedFromHistory {
    pub session: Session,
    pub events: Vec<Event>,
}

pub(crate) async fn start_from_history(
    context: SwitchContext<'_>,
    compile_cwd: Option<&Path>,
    to_harness: &str,
    orchestration: Option<ActiveOrchestration>,
) -> anyhow::Result<StartedFromHistory> {
    let SwitchContext {
        store,
        registry,
        local_cwd,
        ..
    } = context;
    let target = registry.harness(to_harness)?;
    let wire_cwd = target.wire_cwd(local_cwd)?.to_owned();
    let (connection, delegation) =
        open_lead_connection(registry, target, local_cwd, orchestration.as_ref(), true).await?;
    let mut session = connection
        .logged_as(
            LogFields::new()
                .session(context.logical_session_id.to_string())
                .harness(to_harness),
        )
        .new_session(NewSession {
            delegation,
            ..NewSession::in_directory(&wire_cwd)
        })
        .await?;
    let choices = SavedLeadChoices {
        store,
        registry,
        harness: target,
        harness_id: to_harness,
        model_id: None,
    };
    let model_id = match choices.apply(&mut session).await {
        Ok(model_id) => model_id,
        Err(error) => {
            session.shutdown().await;
            return Err(error);
        }
    };
    let binding = Event::HarnessBound {
        harness_id: to_harness.to_owned(),
        native_session_id: session.native_id.clone(),
        cwd: Some(wire_cwd),
        model_id,
        context_owed: Some(OwedContext::Handoff),
    };
    session.summary = start_summary(context, compile_cwd).await?;
    let events = std::iter::once(binding)
        .chain(session.take_notice_events())
        .collect();
    Ok(StartedFromHistory { session, events })
}

async fn start_summary(
    context: SwitchContext<'_>,
    compile_cwd: Option<&Path>,
) -> anyhow::Result<Option<HandoffSummary>> {
    let Some(policy) = context.registry.handoff.as_ref() else {
        return Ok(None);
    };
    let (store, id) = (context.store, context.logical_session_id);
    let head = store.head(id).await?;
    if u64::try_from(head).unwrap_or(0) < policy.minimum_events {
        return Ok(None);
    }
    let artifact = compile_handoff(store, id, compile_cwd, head, LARGEST_PROMPT_BYTES).await?;
    Ok(Some(HandoffSummary::start(
        context.registry.clone(),
        context.local_cwd.to_path_buf(),
        policy.summarize_with.clone(),
        artifact,
    )))
}

pub(crate) async fn record_switch(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    session: Session,
    events: Vec<Event>,
) -> anyhow::Result<Session> {
    if let Err(error) = store.append_batch(logical_session_id, events).await {
        session.shutdown().await;
        return Err(error);
    }
    Ok(session)
}
