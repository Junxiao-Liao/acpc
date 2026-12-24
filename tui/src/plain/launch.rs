use std::path::PathBuf;

use acpc_core::approvals::HeadlessPosture;
use acpc_core::orchestration::consumer_subscription_warning;
use acpc_core::{ActiveOrchestration, LocalEventStore, LocalSettings, Registry};
use anyhow::anyhow;
use rust_i18n::t;
use uuid::Uuid;

use crate::cli::terminal_output::write_stderr_line;
use crate::launch_session::{self, LaunchInput};
use crate::orchestration_output::PlainWorkerTracker;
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
        harness_id: lead_harness(
            launch.resume_id,
            launch.harness.as_deref(),
            &settings,
            &registry,
        )?,
        model_id: lead_model(
            launch.model.as_deref(),
            launch.harness.as_deref(),
            &settings,
        ),
        resume: launch.resume_id,
        forms: launch.prompt.is_none(),
        orchestration: orchestration.as_ref(),
    })
    .await?;
    let _session_lease = launched.session_lease;
    let mut session = launched.session;
    let logical_session_id = launched.logical_session_id;
    write_stderr_line(t!(cli::SESSION_LABEL, id = logical_session_id));
    let mut context = TerminalSessionContext {
        local_cwd: launched.local_cwd,
        current_harness: launched.harness_id,
        orchestration,
        bridge_host: launch.bridge_host,
        bridge_token: launch.bridge_token,
        workers: PlainWorkerTracker,
        detail_full: Default::default(),
        headless_posture: launch.headless_posture,
    };
    let result = Box::pin(terminal::run_plain_or_oneshot(
        &mut session,
        store,
        logical_session_id,
        launch.prompt,
        &mut context,
    ))
    .await;
    session.shutdown().await;
    result
}

fn check_worker_harnesses_and_warn(
    registry: &Registry,
    active: &ActiveOrchestration,
) -> anyhow::Result<()> {
    registry.harness(&active.worker)?;
    if let Some(middle_id) = active.middle.as_deref() {
        registry.harness(middle_id)?;
    }
    write_stderr_line(t!(cli::AUTOMATED_WORKERS_TERMS_WARNING));
    if let Some(warning) =
        consumer_subscription_warning(registry, active.middle.as_deref(), &active.worker)
    {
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
        return Ok(None);
    }
    harness_override
        .or_else(|| settings.effective_lead(registry))
        .map(Some)
        .ok_or_else(|| anyhow!(t!(cli::NO_HARNESSES_CONFIGURED).to_string()))
}

fn lead_model<'a>(
    model_override: Option<&'a str>,
    harness_override: Option<&str>,
    settings: &'a LocalSettings,
) -> Option<&'a str> {
    model_override.or_else(|| {
        if harness_override.is_none() || harness_override == settings.lead_harness.as_deref() {
            settings.lead_model.as_deref()
        } else {
            None
        }
    })
}
