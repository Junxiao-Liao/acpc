use std::path::Path;

use acpc_protocol::events::Event;
use uuid::Uuid;

use crate::handoff::HandoffSource;
use crate::handoff::compile::{compile_handoff, format_handoff};
use crate::handoff::summary::summarize;
use crate::local_events::LocalEventStore;
use crate::native_connection::{NativeConnection, NewSession};
use crate::orchestration::{SessionDelegation, open_lead_connection};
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
        summarized: started.summarized,
    };
    let events = std::iter::once(compiled).chain(started.events).collect();
    Ok((started.session, events))
}

pub(crate) struct StartedFromHistory {
    pub session: Session,
    pub events: Vec<Event>,
    summarized: bool,
}

pub(crate) async fn start_from_history(
    context: SwitchContext<'_>,
    compile_cwd: Option<&Path>,
    to_harness: &str,
    orchestration: Option<ActiveOrchestration>,
) -> anyhow::Result<StartedFromHistory> {
    let SwitchContext {
        store,
        logical_session_id,
        registry,
        local_cwd,
    } = context;
    let target = registry.harness(to_harness)?;
    let (artifact, event_count) = compile_handoff(store, logical_session_id, compile_cwd).await?;
    let mut summarized = false;
    let mut summary = None;
    let policy = registry
        .handoff
        .as_ref()
        .filter(|policy| event_count >= policy.minimum_events);
    if let Some(policy) = policy
        && let Ok(text) = summarize(registry, local_cwd, &policy.summarize_with, &artifact).await
    {
        summarized = true;
        summary = Some(text);
    }
    let handoff = format_handoff(&artifact, summary.as_deref())?;
    let wire_cwd = target.wire_cwd(local_cwd)?.to_owned();
    let (connection, delegation) =
        open_lead_connection(registry, target, local_cwd, orchestration.as_ref(), true).await?;
    let mut session = start_handoff_session(connection, delegation, &wire_cwd, &handoff).await?;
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
    };
    let events = std::iter::once(binding)
        .chain(session.take_notice_events())
        .collect();
    Ok(StartedFromHistory {
        session,
        events,
        summarized,
    })
}

pub async fn start_handoff_session(
    connection: NativeConnection,
    delegation: Option<SessionDelegation>,
    wire_cwd: &str,
    handoff: &str,
) -> anyhow::Result<Session> {
    let takes_context = connection.capabilities().system_prompt;
    let mut session = connection
        .new_session(NewSession {
            context: takes_context.then_some(handoff),
            delegation,
            ..NewSession::in_directory(wire_cwd)
        })
        .await?;
    if takes_context {
        return Ok(session);
    }
    if let Err(error) = send_as_first_prompt(&mut session, handoff).await {
        session.shutdown().await;
        return Err(error);
    }
    Ok(session)
}

async fn send_as_first_prompt(session: &mut Session, handoff: &str) -> anyhow::Result<()> {
    let awaits_instructions = session
        .delegation
        .as_ref()
        .filter(|delegation| delegation.bootstrap_pending);
    let prompt = match awaits_instructions {
        Some(delegation) => {
            crate::orchestration::policy::first_prompt(&delegation.instructions, handoff)?
        }
        None => handoff.to_owned(),
    };
    Box::pin(session.prompt(&prompt, async |_| -> anyhow::Result<()> { Ok(()) })).await?;
    if let Some(delegation) = session.delegation.as_mut() {
        delegation.bootstrap_pending = false;
    }
    Ok(())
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
