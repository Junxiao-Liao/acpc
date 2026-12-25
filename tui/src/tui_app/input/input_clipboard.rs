use acpc_protocol::approvals::PermissionDecision;

use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::clipboard::copy_text;
use crate::tui_app::form_input::handle_form_paste;
use crate::tui_app::overlay_state::{HarnessFormSlot, Overlay};
use crate::tui_app::screen_selection::extract_screen_text;
use crate::tui_app::selection::extract_markdown;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};

pub(crate) fn handle_paste(state: &mut TuiState, text: &str) {
    if let Some(overlay) = &mut state.overlay.overlay {
        match overlay {
            Overlay::Connect(connect) => {
                if let Some(form) = connect.form.as_mut() {
                    match form.focused_slot() {
                        HarnessFormSlot::CommandLine => form.command_line.insert_str(text),
                        HarnessFormSlot::DefaultModel => form.default_model.insert_str(text),
                        HarnessFormSlot::IdOverride => {
                            form.id_override.insert_str(text);
                            form.id_touched = !form.id_override.is_empty();
                        }
                        HarnessFormSlot::Env => form.env.insert_str(text),
                        HarnessFormSlot::Login => form.login.insert_str(text),
                        _ => {}
                    }
                } else if connect.filtering {
                    connect.filter.insert_str(text);
                }
            }
            Overlay::ModelPicker(picker) => {
                picker.query.insert_str(text);
                picker.selected = 0;
                picker.scroll = 0;
            }
            Overlay::Bridge(ov) => match ov.focused {
                0 => ov.origin.insert_str(text),
                1 => ov.token.insert_str(text),
                _ => {}
            },
            Overlay::Form(form) => handle_form_paste(form, text),
            _ => {}
        }
        return;
    }
    state.focus_composer();
    state.composer.editor.insert_str(text);
    state.composer.slash_selected = 0;
    state.composer.file_popup_selected = 0;
}

pub(crate) fn hotkey_to_decision(hotkey: &str) -> PermissionDecision {
    match hotkey {
        "y" => PermissionDecision::Approve,
        "a" => PermissionDecision::AlwaysThisSession,
        "n" => PermissionDecision::Deny,
        _ => PermissionDecision::Cancel,
    }
}

pub(crate) fn copy_active_selection(state: &mut TuiState, metrics: &RenderMetrics) -> bool {
    if let Some(sel) = state.viewport.drag_selection.take()
        && let Some(text) = extract_markdown(&metrics.transcript_cache.lines, &sel)
    {
        let _ = copy_text(&text);
        let lines = text.lines().count().max(1);
        let chars = text.chars().count();
        state.set_toast(
            t!(app::COPIED_LINES_CHARS, lines = lines, chars = chars).into_owned(),
            ToastKind::Success,
        );
        return true;
    }
    if let Some(sel) = state.viewport.screen_selection.take()
        && let Some(buf) = metrics.frame_buffer.as_ref()
        && let Some(text) = extract_screen_text(buf, &sel)
    {
        let _ = copy_text(&text);
        let lines = text.lines().count().max(1);
        state.set_toast(
            t!(app::COPIED_LINES, lines = lines).into_owned(),
            ToastKind::Success,
        );
        return true;
    }
    false
}
