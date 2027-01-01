use super::key_dispatch::handle_key_impl;
use acpc_core::local_events::branch::BranchPoint;
use acpc_core::{Harness, HarnessDefaults, TierSetup};
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent};
use uuid::Uuid;

use crate::tui_app::bridge_overlay::{NewSignIn, SignInRequest};
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::submitted_prompt::SubmittedPrompt;
use crate::tui_app::theme::ThemeId;
use crate::tui_app::ui_chrome::ScrollZone;

#[derive(Clone)]
pub(crate) struct FusionApply {
    pub setup: TierSetup,
    pub opened_setup: Option<TierSetup>,
    pub harness_defaults: Vec<HarnessDefaults>,
    pub apply_to_session: bool,
}

pub(crate) enum UiAction {
    None,
    SubmitPrompt(SubmittedPrompt),
    AskSideQuestion(String),
    ForkSession,
    ContinueFrom {
        point: BranchPoint,
        draft: Option<String>,
    },
    OpenTreeOverlay,
    ExportTranscript {
        path: String,
    },
    TakeCpuProfile {
        seconds: u16,
    },
    CopyConversation,
    LoadOlderHistory,
    CancelTurn,
    ResolvePermission(Uuid, PermissionDecision),
    ResolveForm(Uuid, FormDecision),
    OpenTiers,
    OpenConnect,
    OpenFormModelPicker,
    SyncRegistry,
    ProbeHarness {
        label: String,
        harness_id: Option<String>,
        harness: Harness,
        in_form: bool,
    },
    ProbeActiveHarnessForPicker {
        harness_id: String,
        model_id: Option<String>,
    },
    SaveHarness {
        original_id: Option<String>,
        id: String,
        harness: Harness,
        discovered_models: Vec<SessionModel>,
        discovered_effort_model: Option<String>,
        discovered_effort_options: Vec<SessionConfigChoice>,
        default_effort: Option<String>,
        auto_detect: bool,
    },
    DeleteHarness(String),
    SelectDefaultHarness(String),
    ApplyFusion(FusionApply),
    OpenModePicker,
    SetMode(String),
    CycleMode,
    SetTheme(ThemeId),
    OpenSessionsOverlay,
    ResumeSession(Uuid),
    DeleteSession(Uuid),
    NewSession,
    StartLogin(String),
    CancelLogin,
    OpenFormOverlay,
    EnableBridge {
        origin: String,
        sign_in: Option<NewSignIn>,
    },
    CopyBridgeLink,
    SignInToBridge(SignInRequest),
    DisableBridge,
    ClearBridge,
    OpenBridgeOverlay,
    PostToBoard(String),
    Quit,
}

pub(crate) fn delete_confirmation_answer(code: KeyCode) -> Option<bool> {
    match code {
        KeyCode::Char('y' | 'Y') => Some(true),
        KeyCode::Char('n' | 'N') | KeyCode::Esc => Some(false),
        _ => None,
    }
}

pub(crate) fn handle_key(state: &mut TuiState, key: KeyEvent, metrics: &RenderMetrics) -> UiAction {
    handle_key_impl(state, key, metrics)
}

fn approval_scroll_metrics(metrics: &RenderMetrics, fallback: usize) -> (usize, usize, usize) {
    metrics
        .hit_map
        .scrollbar_for_zone(ScrollZone::Approval)
        .map_or((0, 1, fallback), |scrollbar| {
            (
                scrollbar.max_offset,
                scrollbar.viewport_items,
                scrollbar.offset,
            )
        })
}

pub(super) fn scroll_approval_by(state: &mut TuiState, metrics: &RenderMetrics, delta: isize) {
    let (max_scroll, _, current) = approval_scroll_metrics(metrics, state.overlay.approvals.scroll);
    state.overlay.approvals.scroll = if delta < 0 {
        current.saturating_sub(delta.unsigned_abs())
    } else {
        current.saturating_add(delta as usize).min(max_scroll)
    };
}

pub(super) fn approval_fits_its_card(state: &TuiState, metrics: &RenderMetrics) -> bool {
    let (max_scroll, _, _) = approval_scroll_metrics(metrics, state.overlay.approvals.scroll);
    max_scroll == 0
}

pub(super) fn scroll_approval_page(
    state: &mut TuiState,
    metrics: &RenderMetrics,
    direction: isize,
) {
    let (_, viewport, _) = approval_scroll_metrics(metrics, state.overlay.approvals.scroll);
    scroll_approval_by(
        state,
        metrics,
        direction * (viewport.saturating_sub(1).max(1) as isize),
    );
}
