use std::borrow::Cow;
use std::path::Path;

use acpc_protocol::events::Event;
use rust_i18n::t;
use uuid::Uuid;

use crate::diagnostics::{LogFields, log_error};
use crate::driver_error::{DriverError, classify_driver_error};
use crate::handoff::{SwitchContext, record_switch, start_from_history};
use crate::local_events::{LocalEventStore, StoredBinding};
use crate::native_connection::NativeSessionNotIdle;
use crate::orchestration::open_lead_connection;
use crate::registry::{ActiveOrchestration, Harness, Registry};
use crate::session::Session;
use crate::session_notice::session_notice;
use crate::strings::session_recovery::{
    CONTINUES_FROM_HISTORY, CONTINUES_IN_OTHER_FOLDER, CONTINUES_WITH_OTHER_HARNESS,
    IDLE_HARNESS_DISCONNECTED,
};

pub struct SavedSession<'a> {
    pub store: &'a LocalEventStore,
    pub registry: &'a Registry,
    pub logical_session_id: Uuid,
    pub local_cwd: &'a Path,
    pub forms: bool,
    pub orchestration: Option<ActiveOrchestration>,
}

pub fn harness_was_lost(error: &anyhow::Error) -> bool {
    matches!(
        classify_driver_error(error),
        Some(DriverError::HarnessDisconnected(_) | DriverError::HarnessCrashed(_))
    )
}

pub async fn record_harness_loss(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    error: &anyhow::Error,
) -> String {
    log_error(
        "live_session",
        "idle_harness_disconnected",
        format!("idle harness disconnected: {error:#}"),
        &LogFields::new().session(logical_session_id.to_string()),
    );
    let message = t!(IDLE_HARNESS_DISCONNECTED).to_string();
    let update = session_notice(&message);
    let _ = store
        .enqueue_update(logical_session_id, Event::AgentUpdate { update })
        .await;
    message
}

pub struct ReopenedSession {
    pub session: Session,
    pub harness_id: String,
}

pub async fn reopen_saved_session(saved: SavedSession<'_>) -> anyhow::Result<ReopenedSession> {
    let binding = saved.store.latest_binding(saved.logical_session_id).await?;
    let folder = saved.local_cwd.display();
    let moved = (folder.to_string() != binding.cwd).then(|| {
        t!(
            CONTINUES_IN_OTHER_FOLDER,
            folder = folder,
            previous = binding.cwd
        )
    });
    let (harness_id, changed) = match saved.registry.harness(&binding.harness_id) {
        Ok(harness) if moved.is_none() => {
            if let Some(session) = resume_at_harness(&saved, harness, &binding).await? {
                return Ok(ReopenedSession {
                    session,
                    harness_id: binding.harness_id,
                });
            }
            let forgotten = t!(CONTINUES_FROM_HISTORY, harness = binding.harness_id);
            (binding.harness_id.clone(), Some(forgotten))
        }
        Ok(_) => (binding.harness_id.clone(), None),
        Err(unknown) => {
            let settings = saved.store.load_settings().await?;
            let lead = settings.effective_lead(saved.registry).ok_or(unknown)?;
            let replaced = t!(
                CONTINUES_WITH_OTHER_HARNESS,
                missing = binding.harness_id,
                harness = lead
            );
            (lead.to_owned(), Some(replaced))
        }
    };
    let reasons = moved.into_iter().chain(changed).map(Cow::into_owned);
    let session = Box::pin(continue_from_history(&saved, &harness_id, reasons)).await?;
    Ok(ReopenedSession {
        session,
        harness_id,
    })
}

async fn resume_at_harness(
    saved: &SavedSession<'_>,
    harness: &Harness,
    binding: &StoredBinding,
) -> anyhow::Result<Option<Session>> {
    let (connection, delegation) = open_lead_connection(
        saved.registry,
        harness,
        saved.local_cwd,
        saved.orchestration.as_ref(),
        saved.forms,
    )
    .await?;
    let resumed = connection
        .resume_session(&binding.cwd, &binding.native_session_id, delegation)
        .await;
    match resumed {
        Ok(session) => Ok(Some(session)),
        Err(error) if error.is::<NativeSessionNotIdle>() => Err(error),
        Err(error) => {
            log_error(
                "live_session",
                "native_resume_failed",
                format!("native harness resume failed: {error:#}"),
                &LogFields::new()
                    .session(saved.logical_session_id.to_string())
                    .harness(binding.harness_id.clone()),
            );
            Ok(None)
        }
    }
}

async fn continue_from_history(
    saved: &SavedSession<'_>,
    harness_id: &str,
    reasons: impl Iterator<Item = String>,
) -> anyhow::Result<Session> {
    let context = SwitchContext {
        store: saved.store,
        logical_session_id: saved.logical_session_id,
        registry: saved.registry,
        local_cwd: saved.local_cwd,
    };
    let mut started = Box::pin(start_from_history(
        context,
        Some(saved.local_cwd),
        harness_id,
        saved.orchestration.clone(),
    ))
    .await?;
    reasons.for_each(|reason| started.session.add_notice(reason));
    let events = started
        .events
        .into_iter()
        .chain(started.session.take_notice_events())
        .collect();
    record_switch(
        saved.store,
        saved.logical_session_id,
        started.session,
        events,
    )
    .await
}
