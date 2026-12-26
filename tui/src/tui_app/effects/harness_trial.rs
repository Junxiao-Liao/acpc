use acpc_core::{Harness, HarnessProbeResult, finds_program, probe_harness_auto};
use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use super::background::SaveHarnessRequest;
use crate::strings::app;

#[derive(Default)]
pub(super) struct TrialReport {
    pub note: Option<String>,
    pub problem: Option<String>,
}

pub(super) async fn try_new_harness(
    request: &mut SaveHarnessRequest,
    cancel: &CancellationToken,
) -> TrialReport {
    if !request.auto_detect {
        return TrialReport::default();
    }
    let problem = |text: std::borrow::Cow<'_, str>| TrialReport {
        note: None,
        problem: Some(text.into_owned()),
    };
    if !finds_program(&request.harness, &request.local_cwd) {
        let program = request.harness.command.as_str();
        return problem(t!(app::PROGRAM_NOT_FOUND, program = program));
    }
    if !request.harness.args.is_empty() {
        return TrialReport::default();
    }
    let trial = tokio::select! {
        _ = cancel.cancelled() => None,
        _ = request.quitting.cancelled() => None,
        trial = probe_harness_auto(&request.harness, &request.local_cwd) => Some(trial),
    };
    match trial {
        None => TrialReport::default(),
        Some(Err(error)) => problem(t!(app::TRIAL_FAILED, error = error)),
        Some(Ok((resolved, probe))) => TrialReport {
            note: adopt_trial(request, resolved, probe),
            problem: None,
        },
    }
}

fn adopt_trial(
    request: &mut SaveHarnessRequest,
    resolved: Harness,
    probe: HarnessProbeResult,
) -> Option<String> {
    let note = (resolved.args != request.harness.args).then(|| {
        t!(
            app::DETECTED_COMMAND_NOTE,
            command = resolved.command,
            args = resolved.args.join(" ")
        )
        .into_owned()
    });
    request.harness = resolved;
    if request.discovered_models.is_empty() {
        request.discovered_models = probe.models;
    }
    let is_effort_of_the_same_model = request.discovered_effort_model.is_none()
        || request.discovered_effort_model == probe.current_model;
    if request.discovered_effort_options.is_empty() && is_effort_of_the_same_model {
        request.discovered_effort_model = probe.current_model;
        request.discovered_effort_options = probe.effort_options;
    }
    note
}
