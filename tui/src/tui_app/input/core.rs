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
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
        if copy_active_selection(state, metrics) {
            return UiAction::None;
        }
        if state.cancel_pending_op() {
            return UiAction::None;
        }
        if let Some(overlay) = &state.overlay.overlay {
            if matches!(overlay, Overlay::Connect(connect) if connect.first_run && connect.configured.is_empty())
            {
                return UiAction::Quit;
            }
            state.overlay.overlay = None;
            state.notifications.last_ctrl_c = Some(Instant::now());
            state.set_toast(t!(app::PRESS_CTRL_C_AGAIN).into_owned(), ToastKind::Info);
            return UiAction::None;
        }
        if state.session.active_turn.is_some() {
            state.notifications.last_ctrl_c = None;
            return UiAction::CancelTurn;
        }
        if !state.composer.editor.is_empty() {
            state.composer.editor.clear();
            state.composer.slash_selected = 0;
            state.notifications.last_ctrl_c = None;
            state.set_toast(t!(app::DRAFT_CLEARED).into_owned(), ToastKind::Info);
            return UiAction::None;
        }
        let now = Instant::now();
        if state
            .notifications.last_ctrl_c
            .is_some_and(|prev| now.duration_since(prev) <= Duration::from_secs(2))
        {
            return UiAction::Quit;
        }
        state.notifications.last_ctrl_c = Some(now);
        state.set_toast(t!(app::PRESS_CTRL_C_AGAIN).into_owned(), ToastKind::Info);
        return UiAction::None;
    }
    state.notifications.last_ctrl_c = None;

    if state.overlay.overlay.is_some() {
        return handle_overlay_key(state, key, metrics);
    }

    if key.code == KeyCode::Esc
        && (state.viewport.drag_selection.take().is_some() || state.viewport.screen_selection.take().is_some())
    {
        return UiAction::None;
    }

    if !state.overlay.pending_permissions.is_empty() && state.composer.editor.is_empty() {
        if state.approval_in_grace() {
            return UiAction::None;
        }
        let card = state.overlay.pending_permissions[0].clone();
        let choices = approval_choices(&card);
        let plain_key = !key
            .modifiers
            .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT);
        match key.code {
            KeyCode::Up => {
                scroll_approval_by(state, metrics, -1);
                return UiAction::None;
            }
            KeyCode::Down => {
                scroll_approval_by(state, metrics, 1);
                return UiAction::None;
            }
            KeyCode::PageUp => {
                scroll_approval_page(state, metrics, -1);
                return UiAction::None;
            }
            KeyCode::PageDown => {
                scroll_approval_page(state, metrics, 1);
                return UiAction::None;
            }
            KeyCode::Left => {
                state.overlay.approval_selected = state.overlay.approval_selected.saturating_sub(1);
                return UiAction::None;
            }
            KeyCode::Right => {
                if state.overlay.approval_selected + 1 < choices.len() {
                    state.overlay.approval_selected += 1;
                }
                return UiAction::None;
            }
            KeyCode::Enter if !state.approval_in_grace() => {
                if let Some((hotkey, _)) = choices.get(state.overlay.approval_selected) {
                    return UiAction::ResolvePermission(
                        card.decision_id,
                        hotkey_to_decision(hotkey),
                    );
                }
            }
            KeyCode::Char('y') if plain_key && card.can_approve && !state.approval_in_grace() => {
                return UiAction::ResolvePermission(card.decision_id, PermissionDecision::Approve);
            }
            KeyCode::Char('a')
                if plain_key && card.can_always_this_session && !state.approval_in_grace() =>
            {
                return UiAction::ResolvePermission(
                    card.decision_id,
                    PermissionDecision::AlwaysThisSession,
                );
            }
            KeyCode::Char('n') if plain_key && card.can_deny && !state.approval_in_grace() => {
                return UiAction::ResolvePermission(card.decision_id, PermissionDecision::Deny);
            }
            KeyCode::Esc if !state.approval_in_grace() => {
                return UiAction::ResolvePermission(card.decision_id, PermissionDecision::Cancel);
            }
            _ => {}
        }
    }

    if key.modifiers.contains(KeyModifiers::CONTROL) {
        return match key.code {
            KeyCode::Char('o') => {
                state.streaming.full_detail = !state.streaming.full_detail;
                state.bump_transcript();
                let label = if state.streaming.full_detail {
                    t!(app::FULL_DETAIL)
                } else {
                    t!(app::CONCISE_DETAIL)
                };
                state.set_toast(
                    t!(app::TRANSCRIPT_TOAST, label = label).into_owned(),
                    crate::tui_app::state::ToastKind::Info,
                );
                UiAction::None
            }
            KeyCode::Char('f') => UiAction::OpenFormOverlay,
            KeyCode::Left => {
                state.composer.editor.move_word_left();
                UiAction::None
            }
            KeyCode::Right => {
                state.composer.editor.move_word_right();
                UiAction::None
            }
            KeyCode::Home => {
                state.composer.editor.set_cursor(0);
                UiAction::None
            }
            KeyCode::End => {
                state.composer.editor.move_document_end();
                UiAction::None
            }
            KeyCode::Backspace => {
                state.composer.editor.delete_word_back();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Delete => {
                state.composer.editor.delete_word_forward();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Char('w') | KeyCode::Char('h') => {
                state.composer.editor.delete_word_back();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Char('z') if key.modifiers.contains(KeyModifiers::SHIFT) => {
                state.composer.editor.redo();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Char('z') => {
                state.composer.editor.undo();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Char('Z') => {
                state.composer.editor.redo();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Char('y') => {
                state.composer.editor.redo();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            _ => UiAction::None,
        };
    }

    if key.modifiers.contains(KeyModifiers::ALT) {
        return match key.code {
            KeyCode::Char('w') | KeyCode::Char('W') => {
                state.toggle_workers_focus();
                UiAction::None
            }
            KeyCode::Left => {
                state.composer.editor.move_word_left();
                UiAction::None
            }
            KeyCode::Right => {
                state.composer.editor.move_word_right();
                UiAction::None
            }
            KeyCode::Backspace => {
                state.composer.editor.delete_word_back();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Delete => {
                state.composer.editor.delete_word_forward();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Char('d') => {
                state.composer.editor.delete_word_forward();
                state.composer.slash_selected = 0;
                UiAction::None
            }
            KeyCode::Enter => {
                state.composer.editor.insert_char('\n');
                UiAction::None
            }
            _ => UiAction::None,
        };
    }

    if let Some(call_id) = state.streaming.focused_tool_card.clone() {
        match key.code {
            KeyCode::Enter => {
                if !state.streaming.expanded_tool_cards.remove(&call_id) {
                    state.streaming.expanded_tool_cards.insert(call_id);
                }
                state.bump_transcript();
                return UiAction::None;
            }
            KeyCode::Esc => {
                state.streaming.focused_tool_card = None;
                state.bump_transcript();
                return UiAction::None;
            }
            KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
                state.streaming.focused_tool_card = None;
                state.bump_transcript();
            }
            _ => {}
        }
    }

    if state.streaming.workers_focus == WorkersFocus::Badge {
        match key.code {
            KeyCode::Up | KeyCode::Esc => {
                state.unfocus_workers();
                return UiAction::None;
            }
            KeyCode::Enter | KeyCode::Down => {
                state.focus_workers_list();
                return UiAction::None;
            }
            KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
                state.unfocus_workers();
            }
            _ => return UiAction::None,
        }
    }

    if state.streaming.workers_focus == WorkersFocus::List {
        match key.code {
            KeyCode::Up => {
                state.move_worker_selection(-1);
                return UiAction::None;
            }
            KeyCode::Down => {
                state.move_worker_selection(1);
                return UiAction::None;
            }
            KeyCode::PageUp => {
                state.move_worker_selection(-5);
                return UiAction::None;
            }
            KeyCode::PageDown => {
                state.move_worker_selection(5);
                return UiAction::None;
            }
            KeyCode::Home => {
                state.move_worker_selection(isize::MIN / 2);
                return UiAction::None;
            }
            KeyCode::End => {
                state.move_worker_selection(isize::MAX / 2);
                return UiAction::None;
            }
            KeyCode::Enter => {
                if let Some(worker) = state.selected_worker_key() {
                    state.overlay.overlay = Some(Overlay::WorkerInspector { worker, scroll: 0 });
                }
                return UiAction::None;
            }
            KeyCode::Esc => {
                state.unfocus_workers();
                return UiAction::None;
            }
            KeyCode::Char(_) | KeyCode::Backspace | KeyCode::Delete => {
                state.unfocus_workers();
            }
            _ => return UiAction::None,
        }
    }

    let slash_matches = visible_slash_matches(
        state.composer.editor.text(),
        &state.session.controls,
        &state.session.harness,
        state.composer.slash_popup_dismissed.as_deref(),
    );
    if !slash_matches.is_empty() {
        state.composer.slash_selected = state.composer.slash_selected.min(slash_matches.len() - 1);
        match key.code {
            KeyCode::Up => {
                state.composer.slash_selected = state.composer.slash_selected.saturating_sub(1);
                return UiAction::None;
            }
            KeyCode::Down => {
                if state.composer.slash_selected + 1 < slash_matches.len() {
                    state.composer.slash_selected += 1;
                }
                return UiAction::None;
            }
            KeyCode::Esc => {
                state.composer.slash_popup_dismissed = Some(state.composer.editor.text().to_owned());
                return UiAction::None;
            }
            KeyCode::Enter if key.modifiers.is_empty() => {
                let idx = state.composer.slash_selected.min(slash_matches.len() - 1);
                let chosen = &slash_matches[idx];
                if chosen.fills_on_enter() {
                    state.composer.editor.set_text(chosen.insert_text());
                    state.composer.slash_selected = 0;
                    state.composer.slash_popup_dismissed = None;
                    return UiAction::None;
                }
                state.composer.editor.clear();
                state.composer.slash_selected = 0;
                state.composer.slash_popup_dismissed = None;
                return dispatch_slash_selection(state, chosen);
            }
            KeyCode::Tab if key.modifiers.is_empty() => {
                let idx = state.composer.slash_selected.min(slash_matches.len() - 1);
                let chosen = slash_matches[idx].insert_text();
                state.composer.editor.set_text(chosen);
                state.composer.slash_selected = 0;
                state.composer.slash_popup_dismissed = None;
                return UiAction::None;
            }
            _ => {}
        }
    }

    {
        let token = crate::tui_app::file_completion::at_token_at_cursor(
            state.composer.editor.text(),
            state.composer.editor.cursor(),
        );
        if let Some(token) = token {
            if state.composer.file_popup_dismissed.as_ref() != Some(&(token.start, token.query.clone())) {
                state.composer.file_popup_dismissed = None;
            }
            if state.composer.file_popup_dismissed.is_none() {
                let candidates = state
                    .composer.file_index
                    .clone()
                    .map(|index| crate::tui_app::file_completion::match_files(&token.query, &index, 8))
                    .unwrap_or_default();
                let popup_visible = !candidates.is_empty() || state.composer.file_index_loading;
                if popup_visible {
                    if !candidates.is_empty() {
                        state.composer.file_popup_selected = state
                            .composer.file_popup_selected
                            .min(candidates.len() - 1);
                    }
                    match key.code {
                        KeyCode::Up if !candidates.is_empty() => {
                            state.composer.file_popup_selected = state.composer.file_popup_selected.saturating_sub(1);
                            return UiAction::None;
                        }
                        KeyCode::Down if !candidates.is_empty() => {
                            if state.composer.file_popup_selected + 1 < candidates.len() {
                                state.composer.file_popup_selected += 1;
                            }
                            return UiAction::None;
                        }
                        KeyCode::Esc => {
                            state.composer.file_popup_dismissed = Some((token.start, token.query.clone()));
                            return UiAction::None;
                        }
                        KeyCode::Enter | KeyCode::Tab if key.modifiers.is_empty() => {
                            if candidates.is_empty() {
                                return UiAction::None;
                            }
                            let idx = state.composer.file_popup_selected.min(candidates.len() - 1);
                            let path = candidates[idx].path.clone();
                            if let Some((text, cursor)) =
                                crate::tui_app::file_completion::accept_completion(
                                    state.composer.editor.text(),
                                    state.composer.editor.cursor(),
                                    &path,
                                )
                            {
                                state.composer.editor.set_text(text);
                                state.composer.editor.set_cursor(cursor);
                            }
                            state.composer.file_popup_selected = 0;
                            return UiAction::None;
                        }
                        _ => {}
                    }
                }
            }
        } else {
            state.composer.file_popup_dismissed = None;
            state.composer.file_popup_selected = 0;
        }
    }

    match key.code {
        KeyCode::BackTab => UiAction::CycleMode,
        KeyCode::Tab if key.modifiers.contains(KeyModifiers::SHIFT) => UiAction::CycleMode,
        KeyCode::Esc => {
            if state.cancel_pending_op() {
                UiAction::None
            } else if state.session.active_turn.is_some() {
                UiAction::CancelTurn
            } else {
                UiAction::None
            }
        }
        KeyCode::PageUp => {
            state.scroll_transcript_by(metrics, -8);
            if !state.viewport.follow_tail && state.viewport.scroll_top == 0 && state.session.session_history.can_load_older()
            {
                UiAction::LoadOlderHistory
            } else {
                UiAction::None
            }
        }
        KeyCode::PageDown => {
            state.scroll_transcript_by(metrics, 8);
            UiAction::None
        }
        KeyCode::Home => {
            if state.composer.editor.is_empty() {
                state.scroll_transcript_to(0, metrics);
                if state.session.session_history.can_load_older() {
                    return UiAction::LoadOlderHistory;
                }
            } else {
                state.composer.editor.move_line_start();
            }
            UiAction::None
        }
        KeyCode::End => {
            if state.composer.editor.is_empty() {
                if state.session.session_history.truncated_newer {
                    return UiAction::JumpLatestHistory;
                }
                state.scroll_transcript_bottom();
            } else {
                state.composer.editor.move_line_end();
            }
            UiAction::None
        }
        KeyCode::Left => {
            state.composer.editor.move_left();
            UiAction::None
        }
        KeyCode::Right => {
            state.composer.editor.move_right();
            UiAction::None
        }
        KeyCode::Up => {
            if !state.composer.editor.is_on_first_line() {
                state.composer.editor.move_up();
            } else if !state.composer.history.is_empty() {
                let next = match state.composer.history_index {
                    None => state.composer.history.len() - 1,
                    Some(index) => index.saturating_sub(1),
                };
                state.composer.history_index = Some(next);
                state.composer.editor.set_text(state.composer.history[next].clone());
            }
            UiAction::None
        }
        KeyCode::Down => {
            if !state.composer.editor.is_on_last_line() {
                state.composer.editor.move_down();
            } else if state.composer.history_index.is_none() && state.workers_pane_visible() {
                state.focus_workers_badge();
            } else if let Some(index) = state.composer.history_index {
                if index + 1 < state.composer.history.len() {
                    state.composer.history_index = Some(index + 1);
                    state.composer.editor.set_text(state.composer.history[index + 1].clone());
                } else {
                    state.composer.history_index = None;
                    state.composer.editor.clear();
                }
            }
            UiAction::None
        }
        KeyCode::Enter => {
            if key.modifiers.contains(KeyModifiers::SHIFT) {
                state.composer.editor.insert_char('\n');
                return UiAction::None;
            }
            let text = state.composer.editor.take_trimmed();
            state.composer.history_index = None;
            state.composer.slash_selected = 0;
            state.composer.slash_popup_dismissed = None;
            if text.is_empty() {
                return UiAction::None;
            }
            crate::tui_app::composer_commands::record_prompt_history(state, &text);
            dispatch_composer_line(state, &text)
        }
        KeyCode::Backspace => {
            state.composer.editor.backspace();
            state.composer.slash_selected = 0;
            state.composer.file_popup_selected = 0;
            UiAction::None
        }
        KeyCode::Delete => {
            state.composer.editor.delete();
            state.composer.slash_selected = 0;
            state.composer.file_popup_selected = 0;
            UiAction::None
        }
        KeyCode::Char(ch) => {
            state.composer.editor.insert_char(ch);
            state.composer.slash_selected = 0;
            state.composer.file_popup_selected = 0;
            UiAction::None
        }
        _ => UiAction::None,
    }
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
