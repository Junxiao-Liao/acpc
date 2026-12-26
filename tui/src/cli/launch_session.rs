use std::path::{Path, PathBuf};

use acpc_core::handoff::{HandoffSource, SwitchContext, prepare_switch, start_handoff_session};
use acpc_core::local_events::LocalEventStore;
use acpc_core::local_events::lineage::{
    DEFAULT_PREFIX_BUDGET_CHARS, ForkPoint, compile_verbatim_prefix, fork_session_events,
};
use acpc_core::orchestration::open_lead_connection;
use acpc_core::registry::{ActiveOrchestration, Registry};
use acpc_core::{
    AppliedLeadChoices, Harness, NewSession, SavedLeadChoices, SavedSession, Session, SessionLease,
    reopen_saved_session,
};
use acpc_protocol::events::Event;
use anyhow::Context;
use rust_i18n::t;
use uuid::Uuid;

use crate::strings::cli;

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
    pub is_new: bool,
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
    let harness_id = input.harness_id.unwrap_or(&binding.harness_id);
    let harness = input.registry.harness(harness_id)?;
    let path = input.cwd.unwrap_or_else(|| Path::new(&binding.cwd));
    let local_cwd = canonical_cwd(Some(path))?;
    let session = if harness_id == binding.harness_id {
        Box::pin(reopen_saved_session(SavedSession {
            store: input.store,
            registry: input.registry,
            logical_session_id,
            local_cwd: &local_cwd,
            forms: input.forms,
            orchestration: input.orchestration.cloned(),
        }))
        .await?
    } else {
        Box::pin(prepare_switch(
            SwitchContext {
                store: input.store,
                logical_session_id,
                registry: input.registry,
                local_cwd: &local_cwd,
            },
            HandoffSource {
                harness_id: &binding.harness_id,
                is_local: true,
            },
            harness_id,
            input.orchestration.cloned(),
        ))
        .await?
    };
    let choices = SavedLeadChoices {
        registry: input.registry,
        store: input.store,
        harness,
        harness_id,
        model_id: input.model_id,
    };
    let (session, _) = apply_choices_or_shut_down(choices, session).await?;
    Ok(LaunchedSession {
        session_lease,
        session,
        logical_session_id,
        is_new: false,
        harness_id: harness_id.to_owned(),
        local_cwd,
        orchestration: input.orchestration.cloned(),
    })
}

async fn create(input: LaunchInput<'_>) -> anyhow::Result<LaunchedSession> {
    let logical_session_id = Uuid::new_v4();
    let target = NewSessionTarget::claim(&input, logical_session_id).await?;
    let (connection, delegation) = open_lead_connection(
        target.harness,
        &target.local_cwd,
        input.orchestration,
        input.forms,
    )
    .await?;
    let session = connection
        .new_session(NewSession {
            delegation,
            ..NewSession::in_directory(&target.wire_cwd)
        })
        .await?;
    let (session, requested_model) =
        apply_choices_or_shut_down(target.saved_choices(&input), session).await?;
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
    let (connection, delegation) = open_lead_connection(
        target.harness,
        &target.local_cwd,
        input.orchestration,
        input.forms,
    )
    .await?;
    let session = if conversation.trim().is_empty() {
        connection
            .new_session(NewSession {
                delegation,
                ..NewSession::in_directory(&target.wire_cwd)
            })
            .await
    } else {
        start_handoff_session(connection, delegation, &target.wire_cwd, &conversation, &[]).await
    }?;
    let (session, requested_model) =
        apply_choices_or_shut_down(target.saved_choices(&input), session).await?;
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

    fn saved_choices(&self, input: &LaunchInput<'a>) -> SavedLeadChoices<'a> {
        SavedLeadChoices {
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
            is_new: true,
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

async fn apply_choices_or_shut_down(
    choices: SavedLeadChoices<'_>,
    mut session: Session,
) -> anyhow::Result<(Session, Option<String>)> {
    let error = match choices.apply(&mut session).await {
        Ok(AppliedLeadChoices {
            requested_model,
            refused_model: None,
        }) => return Ok((session, requested_model)),
        Ok(AppliedLeadChoices {
            refused_model: Some(error),
            ..
        })
        | Err(error) => error,
    };
    session.shutdown().await;
    Err(error)
}

pub(crate) fn canonical_cwd(cwd: Option<&Path>) -> anyhow::Result<PathBuf> {
    let cwd = cwd.unwrap_or_else(|| Path::new("."));
    std::fs::canonicalize(cwd)
        .with_context(|| t!(cli::CWD_RESOLVE_FAILED, path = cwd.display()).into_owned())
}
