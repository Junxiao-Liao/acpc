use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::strings::tiers;
use crate::tui_app::background::{
    BgResult, PendingOpKind, ProbeRequest, spawn_probe_harness, spawn_reload_setup,
};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::TuiState;
use crate::tui_app::tiers_state::TiersScreen;

pub(crate) async fn spawn_picker_probe(
    store: &LocalEventStore,
    state: &mut TuiState,
    local_cwd: &Path,
    harness_id: String,
    model_id: Option<String>,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
) {
    let found = state.session.cached_setup.as_ref().and_then(|snap| {
        snap.harnesses
            .iter()
            .find(|(id, _)| id == &harness_id)
            .map(|(_, h)| h.clone())
    });
    let harness = match found {
        Some(h) => Some(h),
        None => store
            .load_registry()
            .await
            .ok()
            .and_then(|reg| reg.harness(&harness_id).ok().cloned()),
    };
    if let Some(harness) = harness {
        let (op_id, cancel) = state.start_pending_op(
            PendingOpKind::ProbingHarness(harness_id.clone()),
            t!(tiers::PROBING_HARNESS, id = harness_id),
        );
        spawn_probe_harness(
            store.clone(),
            ProbeRequest {
                op_id,
                label: harness_id.clone(),
                harness_id: Some(harness_id),
                harness,
                local_cwd: local_cwd.to_path_buf(),
                in_form: false,
                model_id,
            },
            cancel,
            bg_tx.clone(),
        );
    }
}

pub(crate) fn open_tiers(
    store: &LocalEventStore,
    bg_tx: &mpsc::UnboundedSender<BgResult>,
    state: &mut TuiState,
) {
    let refused = state
        .overlay
        .closed_tiers
        .take_if(|screen| screen.refused_draft.is_some());
    let mut screen = refused.unwrap_or_else(|| {
        let snapshot = state.session.cached_setup.clone().unwrap_or_default();
        Box::new(TiersScreen::from_snapshot(snapshot, &state.session.harness))
    });
    screen.loading = true;
    state.overlay.overlay = Some(Overlay::Tiers(screen));
    let op_id = if state.notifications.pending_op.is_none() {
        let (op_id, _) =
            state.start_pending_op(PendingOpKind::LoadingSetup, t!(tiers::LOADING_SETUP));
        Some(op_id)
    } else {
        None
    };
    spawn_reload_setup(op_id, store.clone(), bg_tx.clone());
}
