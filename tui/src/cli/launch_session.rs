use std::path::{Path, PathBuf};

use acpc_core::local_events::LocalEventStore;
use acpc_core::orchestration::{OrchestrationTier, open_delegated_connection};
use acpc_core::registry::{ActiveOrchestration, Registry};
use acpc_core::tier_preferences::resolve_tier_model;
use acpc_core::{
    NativeConnection, Peer, Session, SessionLease, apply_thought_level_if_available,
    clear_placeholder_default_model, connect, record_session_model_effort_options,
    restore_remembered_thought_level_for_tier, resume_logical_session,
};
use acpc_protocol::events::Event;
use acpc_protocol::orchestration::Tier;
use anyhow::Context;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::cli;

use crate::native_session::select_session;

pub(crate) struct LaunchInput<'a> {
    pub registry: &'a Registry,
    pub store: &'a LocalEventStore,
    pub cwd: Option<&'a Path>,
    pub harness_id: Option<&'a str>,
    pub model_id: Option<&'a str>,
    pub resume: Option<Uuid>,
    pub forms: bool,
    pub orchestration: Option<&'a ActiveOrchestration>,
}

pub(crate) struct LaunchedSession {
    pub session_lease: SessionLease,
    pub session: Session,
    pub logical_session_id: Uuid,
    pub harness_id: String,
    pub local_cwd: PathBuf,
    pub orchestration: Option<ActiveOrchestration>,
}

pub(crate) async fn start(input: LaunchInput<'_>) -> anyhow::Result<LaunchedSession> {
    if let Some(logical_session_id) = input.resume {
        return resume(input, logical_session_id).await;
    }
    create(input).await
}

async fn resume(
    input: LaunchInput<'_>,
    logical_session_id: Uuid,
) -> anyhow::Result<LaunchedSession> {
    if !input.store.exists(logical_session_id).await? {
        anyhow::bail!(t!(cli::UNKNOWN_LOGICAL_SESSION).to_string());
    }
    let session_lease = input
        .store
        .try_claim(logical_session_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!(t!(cli::SESSION_ACTIVE_ELSEWHERE).to_string()))?;
    let binding = input.store.latest_binding(logical_session_id).await?;
    let harness = input.registry.harness(&binding.harness_id)?;
    let path = input.cwd.unwrap_or_else(|| Path::new(&binding.cwd));
    let local_cwd = canonical_cwd(Some(path))?;
    let mut session = resume_logical_session(
        harness,
        &local_cwd,
        &binding,
        input.forms,
        input.orchestration,
    )
    .await?;
    if !session.controls().models.is_empty() {
        let _ = input
            .store
            .replace_harness_models(&binding.harness_id, session.controls().models.clone())
            .await;
        clear_placeholder_default_model(
            input.store,
            &binding.harness_id,
            harness.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    record_session_model_effort_options(&session, input.store, &binding.harness_id).await;
    let settings = input.store.load_settings().await.ok();
    let resolution = resolve_tier_model(
        input.store,
        harness,
        &binding.harness_id,
        Tier::Lead,
        input.model_id,
        settings
            .as_ref()
            .and_then(|settings| settings.lead_model.as_deref()),
    )
    .await;
    let requested_model = resolution.model_id.clone();
    if let Some(model_id) = requested_model.as_deref()
        && session.controls().current_model.as_deref() != Some(model_id)
    {
        if let Err(error) = session.set_model(model_id).await {
            session.shutdown().await;
            return Err(error);
        }
        record_session_model_effort_options(&session, input.store, &binding.harness_id).await;
    }
    let applied_effort = match resolution.effort.as_deref() {
        Some(level) => apply_thought_level_if_available(&mut session, level).await,
        None => false,
    };
    if !applied_effort {
        restore_remembered_thought_level_for_tier(
            &mut session,
            input.store,
            &binding.harness_id,
            requested_model.as_deref(),
            Some(Tier::Lead),
        )
        .await;
    }
    if let Ok(settings) = input.store.load_settings().await
        && !settings.approval_mode.trim().is_empty()
        && let Err(error) = session
            .set_mode_or_manual_fallback(&settings.approval_mode)
            .await
    {
        session.shutdown().await;
        return Err(error);
    }
    Ok(LaunchedSession {
        session_lease,
        session,
        logical_session_id,
        harness_id: binding.harness_id,
        local_cwd,
        orchestration: input.orchestration.cloned(),
    })
}

async fn create(input: LaunchInput<'_>) -> anyhow::Result<LaunchedSession> {
    let harness_id = input
        .harness_id
        .ok_or_else(|| anyhow::anyhow!(t!(cli::NO_HARNESS_CONFIGURED_SETUP).to_string()))?;
    let harness = input.registry.harness(harness_id)?;
    let local_cwd = canonical_cwd(input.cwd)?;
    let wire_cwd = harness.wire_cwd(&local_cwd)?.to_owned();
    let logical_session_id = Uuid::new_v4();
    let session_lease = input
        .store
        .try_claim(logical_session_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!(t!(cli::SESSION_ACTIVE_ELSEWHERE).to_string()))?;
    let (connection, delegation) = match input.orchestration {
        Some(active) => {
            let (connection, delegation) = open_delegated_connection(
                harness,
                &local_cwd,
                active,
                OrchestrationTier::Lead,
                input.forms,
            )
            .await?;
            (connection, Some(delegation))
        }
        None => {
            let transport = connect(harness, &local_cwd).await?;
            (
                NativeConnection::open_with_forms(Peer::new(transport), input.forms).await?,
                None,
            )
        }
    };
    let mut session = select_session(connection, &wire_cwd, delegation).await?;
    if !session.controls().models.is_empty() {
        let _ = input
            .store
            .replace_harness_models(harness_id, session.controls().models.clone())
            .await;
        clear_placeholder_default_model(
            input.store,
            harness_id,
            harness.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    record_session_model_effort_options(&session, input.store, harness_id).await;
    let settings = input.store.load_settings().await.ok();
    let resolution = resolve_tier_model(
        input.store,
        harness,
        harness_id,
        Tier::Lead,
        input.model_id,
        settings
            .as_ref()
            .and_then(|settings| settings.lead_model.as_deref()),
    )
    .await;
    let requested_model = resolution.model_id.clone();
    if let Some(model_id) = requested_model.as_deref()
        && session.controls().current_model.as_deref() != Some(model_id)
    {
        if let Err(error) = session.set_model(model_id).await {
            session.shutdown().await;
            return Err(error);
        }
        record_session_model_effort_options(&session, input.store, harness_id).await;
    }
    let applied_effort = match resolution.effort.as_deref() {
        Some(level) => apply_thought_level_if_available(&mut session, level).await,
        None => false,
    };
    if !applied_effort {
        restore_remembered_thought_level_for_tier(
            &mut session,
            input.store,
            harness_id,
            requested_model.as_deref(),
            Some(Tier::Lead),
        )
        .await;
    }
    if let Ok(settings) = input.store.load_settings().await
        && !settings.approval_mode.trim().is_empty()
        && let Err(error) = session
            .set_mode_or_manual_fallback(&settings.approval_mode)
            .await
    {
        session.shutdown().await;
        return Err(error);
    }
    let active_model = session.controls().current_model.clone().or(requested_model);
    if let Err(error) = input.store.create(logical_session_id, &wire_cwd).await {
        session.shutdown().await;
        return Err(error);
    }
    let events = vec![Event::HarnessBound {
        harness_id: harness_id.to_owned(),
        native_session_id: session.native_id.clone(),
        cwd: Some(wire_cwd),
        model_id: active_model,
    }];
    if let Err(error) = input.store.append_batch(logical_session_id, events).await {
        session.shutdown().await;
        return Err(error);
    }
    Ok(LaunchedSession {
        session_lease,
        session,
        logical_session_id,
        harness_id: harness_id.to_owned(),
        local_cwd,
        orchestration: input.orchestration.cloned(),
    })
}

pub(crate) async fn fork_launch(
    input: LaunchInput<'_>,
    forked_logical_session_id: Uuid,
    verbatim_prefix: Option<String>,
) -> anyhow::Result<LaunchedSession> {
    let harness_id = input
        .harness_id
        .ok_or_else(|| anyhow::anyhow!(t!(cli::NO_HARNESS_CONFIGURED_SETUP).to_string()))?;
    let harness = input.registry.harness(harness_id)?;
    let local_cwd = canonical_cwd(input.cwd)?;
    let wire_cwd = harness.wire_cwd(&local_cwd)?.to_owned();
    let logical_session_id = forked_logical_session_id;
    let session_lease = input
        .store
        .try_claim(logical_session_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!(t!(cli::SESSION_ACTIVE_ELSEWHERE).to_string()))?;
    let (connection, delegation) = match input.orchestration {
        Some(active) => {
            let (connection, delegation) = open_delegated_connection(
                harness,
                &local_cwd,
                active,
                OrchestrationTier::Lead,
                input.forms,
            )
            .await?;
            (connection, Some(delegation))
        }
        None => {
            let transport = connect(harness, &local_cwd).await?;
            (
                NativeConnection::open_with_forms(Peer::new(transport), input.forms).await?,
                None,
            )
        }
    };
    let handoff = verbatim_prefix.filter(|prefix| !prefix.trim().is_empty());
    let mut session = match delegation {
        Some(delegation) => {
            connection
                .new_session_with_context_and_delegation(
                    &wire_cwd,
                    handoff.as_deref(),
                    &[],
                    delegation,
                )
                .await
        }
        None => {
            connection
                .new_session_with_context(&wire_cwd, handoff.as_deref(), &[])
                .await
        }
    }?;
    if !session.controls().models.is_empty() {
        let _ = input
            .store
            .replace_harness_models(harness_id, session.controls().models.clone())
            .await;
        clear_placeholder_default_model(
            input.store,
            harness_id,
            harness.default_model.as_deref(),
            &session.controls().models,
            session.controls().current_model.as_deref(),
        )
        .await;
    }
    record_session_model_effort_options(&session, input.store, harness_id).await;
    let settings = input.store.load_settings().await.ok();
    let resolution = resolve_tier_model(
        input.store,
        harness,
        harness_id,
        Tier::Lead,
        input.model_id,
        settings
            .as_ref()
            .and_then(|settings| settings.lead_model.as_deref()),
    )
    .await;
    let requested_model = resolution.model_id.clone();
    if let Some(model_id) = requested_model.as_deref()
        && session.controls().current_model.as_deref() != Some(model_id)
    {
        if let Err(error) = session.set_model(model_id).await {
            session.shutdown().await;
            return Err(error);
        }
        record_session_model_effort_options(&session, input.store, harness_id).await;
    }
    let applied_effort = match resolution.effort.as_deref() {
        Some(level) => apply_thought_level_if_available(&mut session, level).await,
        None => false,
    };
    if !applied_effort {
        restore_remembered_thought_level_for_tier(
            &mut session,
            input.store,
            harness_id,
            requested_model.as_deref(),
            Some(Tier::Lead),
        )
        .await;
    }
    if let Ok(settings) = input.store.load_settings().await
        && !settings.approval_mode.trim().is_empty()
        && let Err(error) = session
            .set_mode_or_manual_fallback(&settings.approval_mode)
            .await
    {
        session.shutdown().await;
        return Err(error);
    }
    let active_model = session.controls().current_model.clone().or(requested_model);
    let events = vec![Event::HarnessBound {
        harness_id: harness_id.to_owned(),
        native_session_id: session.native_id.clone(),
        cwd: Some(wire_cwd),
        model_id: active_model,
    }];
    if let Err(error) = input.store.append_batch(logical_session_id, events).await {
        session.shutdown().await;
        return Err(error);
    }
    Ok(LaunchedSession {
        session_lease,
        session,
        logical_session_id,
        harness_id: harness_id.to_owned(),
        local_cwd,
        orchestration: input.orchestration.cloned(),
    })
}

pub(crate) fn canonical_cwd(cwd: Option<&Path>) -> anyhow::Result<PathBuf> {
    let cwd = cwd.unwrap_or_else(|| Path::new("."));
    std::fs::canonicalize(cwd)
        .with_context(|| t!(cli::CWD_RESOLVE_FAILED, path = cwd.display()).into_owned())
}
