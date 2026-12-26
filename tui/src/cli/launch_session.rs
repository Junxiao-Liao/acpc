use std::path::{Path, PathBuf};

use acpc_core::handoff::start_handoff_session;
use acpc_core::local_events::LocalEventStore;
use acpc_core::local_events::lineage::{
    DEFAULT_PREFIX_BUDGET_CHARS, ForkPoint, compile_verbatim_prefix, fork_session_events,
};
use acpc_core::orchestration::{SessionDelegation, open_delegated_connection};
use acpc_core::registry::{ActiveOrchestration, Registry};
use acpc_core::tier_preferences::resolve_lead_model;
use acpc_core::{
    Harness, NativeConnection, Session, SessionLease, apply_thought_level_if_available,
    clear_placeholder_default_model, record_session_model_effort_options,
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
        return Box::pin(resume(input, logical_session_id)).await;
    }
    Box::pin(create(input)).await
}

async fn resume(
    input: LaunchInput<'_>,
    logical_session_id: Uuid,
) -> anyhow::Result<LaunchedSession> {
    if !input.store.exists(logical_session_id).await? {
        anyhow::bail!(t!(cli::UNKNOWN_LOGICAL_SESSION, id = logical_session_id).to_string());
    }
    let session_lease = claim_session(input.store, logical_session_id).await?;
    let binding = input.store.latest_binding(logical_session_id).await?;
    let harness = input.registry.harness(&binding.harness_id)?;
    let path = input.cwd.unwrap_or_else(|| Path::new(&binding.cwd));
    let local_cwd = canonical_cwd(Some(path))?;
    let session = resume_logical_session(
        harness,
        &local_cwd,
        &binding,
        input.forms,
        input.orchestration,
    )
    .await?;
    let preferences = LeadPreferences {
        registry: input.registry,
        store: input.store,
        harness,
        harness_id: &binding.harness_id,
        model_id: input.model_id,
    };
    let (session, _) = preferences.apply_or_shut_down(session).await?;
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
    let logical_session_id = Uuid::new_v4();
    let target = NewSessionTarget::claim(&input, logical_session_id).await?;
    let (connection, delegation) = open_lead_connection(&input, &target).await?;
    let session = select_session(connection, &target.wire_cwd, delegation).await?;
    let (session, requested_model) = target
        .preferences(&input)
        .apply_or_shut_down(session)
        .await?;
    if let Err(error) = input
        .store
        .create(logical_session_id, &target.wire_cwd)
        .await
    {
        session.shutdown().await;
        return Err(error);
    }
    target.bind(&input, session, requested_model).await
}

pub(crate) async fn fork_launch(
    input: LaunchInput<'_>,
    point: ForkPoint,
) -> anyhow::Result<LaunchedSession> {
    let target = NewSessionTarget::claim(&input, Uuid::new_v4()).await?;
    let conversation =
        compile_verbatim_prefix(input.store, point, DEFAULT_PREFIX_BUDGET_CHARS).await?;
    let (connection, delegation) = open_lead_connection(&input, &target).await?;
    let session = if conversation.trim().is_empty() {
        select_session(connection, &target.wire_cwd, delegation).await
    } else {
        start_handoff_session(connection, delegation, &target.wire_cwd, &conversation, &[]).await
    }?;
    let (session, requested_model) = target
        .preferences(&input)
        .apply_or_shut_down(session)
        .await?;
    let copied = fork_session_events(
        input.store,
        point,
        target.logical_session_id,
        &target.wire_cwd,
    )
    .await;
    if let Err(error) = copied {
        session.shutdown().await;
        return Err(error);
    }
    target.bind(&input, session, requested_model).await
}

struct NewSessionTarget<'a> {
    harness_id: &'a str,
    harness: &'a Harness,
    local_cwd: PathBuf,
    wire_cwd: String,
    logical_session_id: Uuid,
    session_lease: SessionLease,
}

impl<'a> NewSessionTarget<'a> {
    async fn claim(input: &LaunchInput<'a>, logical_session_id: Uuid) -> anyhow::Result<Self> {
        let harness_id = input
            .harness_id
            .ok_or_else(|| anyhow::anyhow!(t!(cli::NO_HARNESSES_CONFIGURED).to_string()))?;
        let harness = input.registry.harness(harness_id)?;
        let local_cwd = canonical_cwd(input.cwd)?;
        let wire_cwd = harness.wire_cwd(&local_cwd)?.to_owned();
        let session_lease = claim_session(input.store, logical_session_id).await?;
        Ok(Self {
            harness_id,
            harness,
            local_cwd,
            wire_cwd,
            logical_session_id,
            session_lease,
        })
    }

    fn preferences(&self, input: &LaunchInput<'a>) -> LeadPreferences<'a> {
        LeadPreferences {
            registry: input.registry,
            store: input.store,
            harness: self.harness,
            harness_id: self.harness_id,
            model_id: input.model_id,
        }
    }

    async fn bind(
        self,
        input: &LaunchInput<'_>,
        session: Session,
        requested_model: Option<String>,
    ) -> anyhow::Result<LaunchedSession> {
        let active_model = session.controls().current_model.clone().or(requested_model);
        let binding = Event::HarnessBound {
            harness_id: self.harness_id.to_owned(),
            native_session_id: session.native_id.clone(),
            cwd: Some(self.wire_cwd),
            model_id: active_model,
        };
        let events = std::iter::once(binding)
            .chain(session.looser_mode_event())
            .collect();
        if let Err(error) = input
            .store
            .append_batch(self.logical_session_id, events)
            .await
        {
            session.shutdown().await;
            return Err(error);
        }
        Ok(LaunchedSession {
            session_lease: self.session_lease,
            session,
            logical_session_id: self.logical_session_id,
            harness_id: self.harness_id.to_owned(),
            local_cwd: self.local_cwd,
            orchestration: input.orchestration.cloned(),
        })
    }
}

async fn claim_session(
    store: &LocalEventStore,
    logical_session_id: Uuid,
) -> anyhow::Result<SessionLease> {
    store
        .try_claim(logical_session_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!(t!(cli::SESSION_ACTIVE_ELSEWHERE).to_string()))
}

async fn open_lead_connection(
    input: &LaunchInput<'_>,
    target: &NewSessionTarget<'_>,
) -> anyhow::Result<(NativeConnection, Option<SessionDelegation>)> {
    let Some(active) = input.orchestration else {
        let connection =
            NativeConnection::launch(target.harness, &target.local_cwd, input.forms).await?;
        return Ok((connection, None));
    };
    let (connection, delegation) = open_delegated_connection(
        target.harness,
        &target.local_cwd,
        active,
        Tier::Lead,
        input.forms,
    )
    .await?;
    Ok((connection, Some(delegation)))
}

struct LeadPreferences<'a> {
    registry: &'a Registry,
    store: &'a LocalEventStore,
    harness: &'a Harness,
    harness_id: &'a str,
    model_id: Option<&'a str>,
}

impl LeadPreferences<'_> {
    async fn apply_or_shut_down(
        &self,
        mut session: Session,
    ) -> anyhow::Result<(Session, Option<String>)> {
        self.remember_offered_controls(&session).await;
        let applied = match self.apply_model_and_effort(&mut session).await {
            Ok(requested_model) => self
                .apply_approval_mode(&mut session)
                .await
                .map(|()| requested_model),
            Err(error) => Err(error),
        };
        match applied {
            Ok(requested_model) => Ok((session, requested_model)),
            Err(error) => {
                session.shutdown().await;
                Err(error)
            }
        }
    }

    async fn remember_offered_controls(&self, session: &Session) {
        let controls = session.controls();
        if !controls.models.is_empty() {
            let _ = self
                .store
                .replace_harness_models(self.harness_id, controls.models.clone())
                .await;
            clear_placeholder_default_model(
                self.store,
                self.harness_id,
                self.harness.default_model.as_deref(),
                &controls.models,
                controls.current_model.as_deref(),
            )
            .await;
        }
        record_session_model_effort_options(session, self.store, self.harness_id).await;
    }

    async fn apply_model_and_effort(
        &self,
        session: &mut Session,
    ) -> anyhow::Result<Option<String>> {
        let settings = self.store.load_settings().await.ok();
        let resolution = resolve_lead_model(
            self.store,
            self.harness,
            self.harness_id,
            self.model_id,
            settings
                .as_ref()
                .and_then(|settings| settings.lead_model_for(self.harness_id, self.registry)),
        )
        .await;
        let requested_model = resolution.model_id;
        if let Some(model_id) = requested_model.as_deref()
            && session.controls().current_model.as_deref() != Some(model_id)
        {
            session.set_model(model_id).await?;
            record_session_model_effort_options(session, self.store, self.harness_id).await;
        }
        let applied_effort = match resolution.effort.as_deref() {
            Some(level) => apply_thought_level_if_available(session, level).await,
            None => false,
        };
        if !applied_effort {
            restore_remembered_thought_level_for_tier(
                session,
                self.store,
                self.harness_id,
                requested_model.as_deref(),
                Some(Tier::Lead),
            )
            .await;
        }
        Ok(requested_model)
    }

    async fn apply_approval_mode(&self, session: &mut Session) -> anyhow::Result<()> {
        if let Ok(settings) = self.store.load_settings().await
            && !settings.approval_mode.trim().is_empty()
        {
            session
                .set_mode_or_manual_fallback(&settings.approval_mode)
                .await?;
        }
        Ok(())
    }
}

pub(crate) fn canonical_cwd(cwd: Option<&Path>) -> anyhow::Result<PathBuf> {
    let cwd = cwd.unwrap_or_else(|| Path::new("."));
    std::fs::canonicalize(cwd)
        .with_context(|| t!(cli::CWD_RESOLVE_FAILED, path = cwd.display()).into_owned())
}
