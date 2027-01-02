use std::path::PathBuf;

use acpc_core::approvals::HeadlessPosture;
use acpc_core::diagnostics::program_is_ready;
use acpc_core::orchestration::consumer_subscription_warning;
use acpc_core::{ActiveOrchestration, LocalEventStore, LocalSettings, Registry, Session};
use anyhow::anyhow;
use rust_i18n::t;
use tokio_util::task::AbortOnDropHandle;
use uuid::Uuid;

use crate::cli::saved_sessions::tell_how_to_resume;
use crate::cli::terminal_output::write_stderr_line;
use crate::launch_session::{self, LaunchInput};
use crate::strings::cli;
use crate::terminal;
use crate::terminal_session::TerminalSessionContext;

pub(crate) struct PlainLaunch {
    pub cwd: Option<PathBuf>,
    pub harness: Option<String>,
    pub model: Option<String>,
    pub resume_id: Option<Uuid>,
    pub prompt: Option<String>,
    pub orchestration_override: Option<ActiveOrchestration>,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
    pub headless_posture: HeadlessPosture,
}

pub(crate) async fn run(store: &LocalEventStore, launch: PlainLaunch) -> anyhow::Result<()> {
    let registry = store.load_registry().await?;
    let settings = store.load_settings().await?;
    let orchestration = launch
        .orchestration_override
        .or_else(|| settings.active_orchestration());
    if let Some(active) = orchestration.as_ref() {
        check_worker_harnesses_and_warn(&registry, active)?;
    }
    let launched = launch_session::start(LaunchInput {
        registry: &registry,
        store,
        cwd: launch.cwd.as_deref(),
        folder_if_missing: None,
        harness_id: lead_harness(
            launch.resume_id,
            launch.harness.as_deref(),
            &settings,
            &registry,
        )?,
        model_id: launch.model.as_deref(),
        resume: launch.resume_id,
        forms: launch.prompt.is_none(),
        orchestration: orchestration.as_ref(),
    })
    .await?;
    let _session_lease = launched.session_lease;
    let mut session = launched.session;
    let logical_session_id = launched.logical_session_id;
    let _storage_problems =
        AbortOnDropHandle::new(tokio::spawn(tell_storage_problems(store.clone())));
    write_stderr_line(t!(cli::SESSION_LABEL, id = logical_session_id));
    write_opening_notices(&session);
    for text in store.take_waiting_prompts(logical_session_id).await? {
        write_stderr_line(t!(cli::NOT_SENT, text = text));
    }
    let mut context = TerminalSessionContext {
        local_cwd: launched.local_cwd,
        current_harness: launched.harness_id,
        orchestration,
        bridge_host: launch.bridge_host,
        bridge_token: launch.bridge_token,
        detail_full: Default::default(),
        headless_posture: launch.headless_posture,
    };
    program_is_ready();
    let is_conversation = launch.prompt.is_none();
    let result = Box::pin(terminal::run_plain_or_oneshot(
        &mut session,
        store,
        logical_session_id,
        launch.prompt,
        &mut context,
    ))
    .await;
    session.shutdown().await;
    if is_conversation {
        tell_how_to_resume(store, logical_session_id).await;
    }
    result
}

async fn tell_storage_problems(store: LocalEventStore) {
    let mut problems = store.storage_problem();
    loop {
        let problem = problems.wait_for(Option::is_some).await;
        let Some(error) = problem.ok().and_then(|problem| problem.clone()) else {
            return;
        };
        write_stderr_line(t!(cli::HISTORY_NOT_SAVED_NOW, error = error));
        let saved_again = tokio::select! {
            _ = problems.wait_for(Option::is_none) => true,
            _ = tokio::signal::ctrl_c() => false,
        };
        if saved_again {
            write_stderr_line(t!(cli::HISTORY_SAVED_AGAIN));
        } else {
            store.give_up_waiting(None).await;
            let _ = problems.wait_for(Option::is_none).await;
        }
    }
}

pub(crate) fn write_opening_notices(session: &Session) {
    session.opening_notices().iter().for_each(write_stderr_line);
}

fn check_worker_harnesses_and_warn(
    registry: &Registry,
    active: &ActiveOrchestration,
) -> anyhow::Result<()> {
    let active = active.with_registered_harnesses(registry)?;
    if let Some(warning) = consumer_subscription_warning(registry, &active) {
        write_stderr_line(warning);
    }
    Ok(())
}

fn lead_harness<'a>(
    resume_id: Option<Uuid>,
    harness_override: Option<&'a str>,
    settings: &'a LocalSettings,
    registry: &'a Registry,
) -> anyhow::Result<Option<&'a str>> {
    if resume_id.is_some() {
        return Ok(harness_override);
    }
    harness_override
        .or_else(|| settings.effective_lead(registry))
        .map(Some)
        .ok_or_else(|| anyhow!(t!(cli::NO_HARNESSES_CONFIGURED).to_string()))
}
