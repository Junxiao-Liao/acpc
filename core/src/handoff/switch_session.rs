use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;

use acpc_protocol::events::Event;
use anyhow::anyhow;
use rust_i18n::t;
use uuid::Uuid;

use super::strings::{ADDITIONAL_DIRECTORY_NOT_UTF8, ADDITIONAL_DIRECTORY_UNRESOLVED};
use crate::handoff::HandoffSource;
use crate::handoff::compile::{compile_handoff, format_handoff};
use crate::handoff::summary::summarize;
use crate::local_events::LocalEventStore;
use crate::model_effort::{
    apply_thought_level_if_available, restore_remembered_thought_level_for_tier,
};
use crate::native_connection::NativeConnection;
use crate::orchestration::{OrchestrationTier, SessionDelegation, open_delegated_connection};
use crate::peer::Peer;
use crate::registry::{ActiveOrchestration, Registry};
use crate::session::Session;
use crate::tier_preferences::resolve_tier_model;
use crate::transport::connect;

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
    let SwitchContext {
        store,
        logical_session_id,
        registry,
        local_cwd,
    } = context;
    let target = registry.harness(to_harness)?;
    let compile_cwd = source.is_local.then_some(local_cwd);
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
        open_target_connection(target, local_cwd, orchestration.as_ref()).await?;
    let capabilities = connection.capabilities();
    let additional_directories = if capabilities.additional_directories {
        match target_directories(registry, local_cwd).await {
            Ok(directories) => directories,
            Err(error) => {
                connection.shutdown().await;
                return Err(error);
            }
        }
    } else {
        Vec::new()
    };
    let mut session = start_handoff_session(
        connection,
        delegation,
        &wire_cwd,
        &handoff,
        &additional_directories,
    )
    .await?;
    let requested_model =
        match apply_target_configuration(&mut session, store, target, to_harness).await {
            Ok(model) => model,
            Err(error) => {
                session.shutdown().await;
                return Err(error);
            }
        };
    let active_model = session.controls().current_model.clone().or(requested_model);
    let events = vec![
        Event::HandoffCompiled {
            from_harness: source.harness_id.to_owned(),
            to_harness: to_harness.to_owned(),
            summarized,
        },
        Event::HarnessBound {
            harness_id: to_harness.to_owned(),
            native_session_id: session.native_id.clone(),
            cwd: Some(wire_cwd),
            model_id: active_model,
        },
    ];
    Ok((session, events))
}

async fn open_target_connection(
    target: &crate::registry::Harness,
    local_cwd: &Path,
    orchestration: Option<&ActiveOrchestration>,
) -> anyhow::Result<(NativeConnection, Option<SessionDelegation>)> {
    match orchestration {
        Some(active) => {
            let (connection, delegation) =
                open_delegated_connection(target, local_cwd, active, OrchestrationTier::Lead, true)
                    .await?;
            Ok((connection, Some(delegation)))
        }
        None => {
            let transport = connect(target, local_cwd).await?;
            Ok((
                NativeConnection::open_with_forms(Peer::new(transport), true).await?,
                None,
            ))
        }
    }
}

async fn start_handoff_session(
    connection: NativeConnection,
    delegation: Option<SessionDelegation>,
    wire_cwd: &str,
    handoff: &str,
    additional_directories: &[String],
) -> anyhow::Result<Session> {
    let capabilities = connection.capabilities();
    let session = if capabilities.system_prompt {
        match delegation {
            Some(delegation) => {
                connection
                    .new_session_with_context_and_delegation(
                        wire_cwd,
                        Some(handoff),
                        additional_directories,
                        delegation,
                    )
                    .await?
            }
            None => {
                connection
                    .new_session_with_context(wire_cwd, Some(handoff), additional_directories)
                    .await?
            }
        }
    } else {
        let mut session = match delegation {
            Some(delegation) => {
                connection
                    .new_session_with_context_and_delegation(
                        wire_cwd,
                        None,
                        additional_directories,
                        delegation,
                    )
                    .await?
            }
            None => {
                connection
                    .new_session_with_context(wire_cwd, None, additional_directories)
                    .await?
            }
        };
        let handoff_prompt = match session
            .delegation
            .as_ref()
            .filter(|delegation| delegation.bootstrap_pending)
        {
            Some(delegation) => {
                crate::orchestration::policy::first_prompt(&delegation.instructions, handoff)?
            }
            None => handoff.to_owned(),
        };
        let result = {
            let prompt: Pin<Box<dyn Future<Output = anyhow::Result<()>> + Send + '_>> = Box::pin(
                session.prompt(&handoff_prompt, async |_| -> anyhow::Result<()> { Ok(()) }),
            );
            prompt.await
        };
        if let Err(error) = result {
            session.shutdown().await;
            return Err(error);
        }
        if let Some(delegation) = session.delegation.as_mut() {
            delegation.bootstrap_pending = false;
        }
        session
    };
    Ok(session)
}

async fn apply_target_configuration(
    session: &mut Session,
    store: &LocalEventStore,
    target: &crate::registry::Harness,
    to_harness: &str,
) -> anyhow::Result<Option<String>> {
    if !session.controls().models.is_empty() {
        let _ = store
            .replace_harness_models(to_harness, session.controls().models.clone())
            .await;
        crate::tier_preferences::clear_placeholder_default_model(
            store,
            to_harness,
            target.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    crate::model_effort::record_session_model_effort_options(session, store, to_harness).await;
    let settings = store.load_settings().await.ok();
    let resolution = resolve_tier_model(
        store,
        target,
        to_harness,
        acpc_protocol::orchestration::Tier::Lead,
        None,
        settings.as_ref().and_then(|settings| {
            if settings.lead_harness.as_deref() == Some(to_harness) {
                settings.lead_model.as_deref()
            } else {
                None
            }
        }),
    )
    .await;
    let requested_model = resolution.model_id.clone();
    if let Some(model_id) = requested_model.as_deref()
        && session.set_model(model_id).await.is_ok()
    {
        crate::model_effort::record_session_model_effort_options(session, store, to_harness).await;
    }
    let applied_effort = match resolution.effort.as_deref() {
        Some(level) => apply_thought_level_if_available(session, level).await,
        None => false,
    };
    if !applied_effort {
        restore_remembered_thought_level_for_tier(
            session,
            store,
            to_harness,
            requested_model.as_deref(),
            Some(acpc_protocol::orchestration::Tier::Lead),
        )
        .await;
    }
    if let Ok(settings) = store.load_settings().await
        && !settings.approval_mode.trim().is_empty()
    {
        session
            .set_mode_or_manual_fallback(&settings.approval_mode)
            .await?;
    }
    Ok(requested_model)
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

async fn target_directories(registry: &Registry, local_cwd: &Path) -> anyhow::Result<Vec<String>> {
    let mut directories = Vec::new();
    for directory in &registry.additional_directories {
        let path = PathBuf::from(directory);
        let path = if path.is_absolute() {
            path
        } else {
            local_cwd.join(path)
        };
        let path = tokio::fs::canonicalize(path)
            .await
            .map_err(|_| anyhow!(t!(ADDITIONAL_DIRECTORY_UNRESOLVED).to_string()))?;
        if !path.is_dir() {
            return Err(anyhow!(t!(ADDITIONAL_DIRECTORY_UNRESOLVED).to_string()));
        }
        directories.push(
            path.to_str()
                .ok_or_else(|| anyhow!(t!(ADDITIONAL_DIRECTORY_NOT_UTF8).to_string()))?
                .to_owned(),
        );
    }
    Ok(directories)
}
