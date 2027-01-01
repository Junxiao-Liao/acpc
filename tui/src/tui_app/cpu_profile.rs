use std::path::{Path, PathBuf};

use acpc_core::diagnostics::{SavedCpuProfile, start_cpu_profile};
use rust_i18n::t;

use crate::strings::commands;
use crate::tui_app::actions::IdleActionContext;
use crate::tui_app::background::BgResult;
use crate::tui_app::state::{ToastKind, TuiState};

pub(crate) fn take_cpu_profile(ctx: &mut IdleActionContext<'_>, seconds: u16) {
    let saved = match start_cpu_profile(seconds) {
        Ok(saved) => saved,
        Err(refusal) => {
            return ctx.state.set_toast(refusal.to_string(), ToastKind::Info);
        }
    };
    ctx.state.set_toast(
        t!(commands::PROFILE_STARTED, seconds = seconds),
        ToastKind::Info,
    );
    let results = ctx.bg_tx.clone();
    tokio::spawn(async move {
        if let Ok(saved) = saved.await {
            let saved = saved.map_err(|error| format!("{error:#}"));
            let _ = results.send(BgResult::CpuProfileSaved(saved));
        }
    });
}

pub(crate) fn show_cpu_profile(state: &mut TuiState, saved: Result<PathBuf, String>) {
    match saved {
        Ok(path) => state.set_toast(saved_line(&path), ToastKind::Success),
        Err(error) => state.set_toast(failure_line(&error), ToastKind::Error),
    }
}

pub(crate) fn cpu_profile_line(saved: &SavedCpuProfile) -> String {
    match saved {
        Ok(path) => saved_line(path),
        Err(error) => failure_line(&format!("{error:#}")),
    }
}

fn saved_line(path: &Path) -> String {
    t!(commands::PROFILE_SAVED, path = path.display()).into_owned()
}

fn failure_line(error: &str) -> String {
    t!(commands::PROFILE_FAILED, error = error).into_owned()
}
