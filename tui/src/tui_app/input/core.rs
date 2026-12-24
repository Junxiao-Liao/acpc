use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::input_clipboard::{copy_active_selection, hotkey_to_decision};
use std::time::{Duration, Instant};

use acpc_core::{DelegationPolicy, Harness, TierMode};
use acpc_protocol::approvals::PermissionDecision;
use acpc_protocol::capabilities::{SessionConfigChoice, SessionModel};
use acpc_protocol::elicitation::FormDecision;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use uuid::Uuid;

use crate::tui_app::commands::visible_slash_matches;
use crate::tui_app::composer_commands::{dispatch_composer_line, dispatch_slash_selection};
use crate::tui_app::input_overlays::handle_overlay_key;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render_approval::approval_choices;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState, WorkersFocus};
use crate::tui_app::theme::ThemeId;
use crate::tui_app::ui_chrome::ScrollZone;

pub struct FusionApply {
    pub tier_mode: TierMode,
    pub lead_harness: String,
    pub lead_model: Option<String>,
    pub lead_effort: Option<String>,
    pub middle_harness: Option<String>,
    pub middle_model: Option<String>,
    pub middle_effort: Option<String>,
    pub worker_harness: Option<String>,
    pub worker_model: Option<String>,
    pub worker_effort: Option<String>,
    pub delegation_policy: DelegationPolicy,
    pub delegation_timeout_secs: u64,
    pub allow_automated_workers: bool,
    pub harness_defaults: Vec<(String, Option<String>, Option<String>)>,
    pub apply_to_session: bool,
}

pub enum UiAction {
    None,
    SubmitPrompt(String),
    ForkSession {
        up_to_seq: Option<i64>,
    },
    OpenTreeOverlay,
    ExportTranscript {
        path: Option<String>,
    },
    LoadOlderHistory,
    JumpLatestHistory,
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
    NewSession,
    StartLogin(String),
    OpenFormOverlay,
    EnableBridge {
        origin: String,
        token: Option<String>,
    },
    DisableBridge,
    ClearBridge,
    OpenBridgeOverlay,
    Quit,
}

pub fn handle_key(state: &mut TuiState, key: KeyEvent, metrics: &RenderMetrics) -> UiAction {
    handle_key_impl(state, key, metrics)
}

fn approval_scroll_metrics(metrics: &RenderMetrics, fallback: usize) -> (usize, usize, usize) {
    metrics
        .hit_map
        .scrollbar_for_zone(ScrollZone::Approval)
        .map(|scrollbar| {
            (
                scrollbar.max_offset,
                scrollbar.viewport_items,
                scrollbar.offset,
            )
        })
        .unwrap_or((0, 1, fallback))
}

fn scroll_approval_by(state: &mut TuiState, metrics: &RenderMetrics, delta: isize) {
    let (max_scroll, _, current) = approval_scroll_metrics(metrics, state.overlay.approval_scroll);
    state.overlay.approval_scroll = if delta < 0 {
        current.saturating_sub(delta.unsigned_abs())
    } else {
        current.saturating_add(delta as usize).min(max_scroll)
    };
}

fn scroll_approval_page(state: &mut TuiState, metrics: &RenderMetrics, direction: isize) {
    let (_, viewport, _) = approval_scroll_metrics(metrics, state.overlay.approval_scroll);
    scroll_approval_by(
        state,
        metrics,
        direction * (viewport.saturating_sub(1).max(1) as isize),
    );
}

include!("handle_key_impl.rs");
