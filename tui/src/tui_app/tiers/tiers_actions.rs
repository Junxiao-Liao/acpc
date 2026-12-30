use std::path::Path;

use acpc_core::LocalEventStore;
use tokio::sync::mpsc;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::background::{BgResult, PendingOpKind, ProbeRequest, spawn_probe_harness};
use crate::tui_app::state::TuiState;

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
            t!(app::OP_PROBING, label = harness_id),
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
