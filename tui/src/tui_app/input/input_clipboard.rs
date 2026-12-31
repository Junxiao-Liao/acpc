use crate::tui_app::board_view::paste_into_board;
use crate::tui_app::clipboard::copy_with_notice;
use crate::tui_app::form_input::handle_form_paste;
use crate::tui_app::overlay_state::{Overlay, SetupTab, suggested_session_row};
use crate::tui_app::screen_selection::extract_screen_text;
use crate::tui_app::selection::extract_markdown;
use crate::tui_app::state::{RenderMetrics, TuiState};

pub(crate) fn handle_paste(state: &mut TuiState, text: &str) {
    let open_session = state.open_session_id();
    if let Some(overlay) = &mut state.overlay.overlay {
        match overlay {
            Overlay::Setup(setup) => match setup.active_tab {
                SetupTab::Harnesses => {
                    if let Some(form) = setup.connect.form.as_mut() {
                        if let Some(input) = form.text_input_mut(form.focused) {
                            input.insert_str(text);
                        }
                    } else if setup.connect.filtering {
                        setup.connect.filter.insert_str(text.trim());
                        setup.connect.right_selected = 0;
                        setup.connect.right_scroll = 0;
                    }
                }
                SetupTab::Tiers => setup.tiers.paste_into_note(text),
            },
            Overlay::ModelPicker(picker) => {
                picker.query.insert_str(text.trim());
                picker.selected = 0;
                picker.scroll = 0;
                picker.sync_effort_to_highlighted();
            }
            Overlay::Bridge(ov) => {
                if let Some(input) = ov.focused_input_mut() {
                    input.insert_str(text);
                }
            }
            Overlay::Board(view) => paste_into_board(&mut state.streaming.boards, view, text),
            Overlay::Form(form) => handle_form_paste(form, text),
            Overlay::Sessions {
                sessions,
                selected,
                scroll,
                query,
                pending_delete,
            } if pending_delete.is_none() => {
                query.insert_str(text.trim().lines().next().unwrap_or_default());
                *selected = suggested_session_row(sessions, query.value(), open_session);
                *scroll = 0;
            }
            _ => {}
        }
        return;
    }
    state.focus_composer();
    state.overlay.approvals.focused_over_draft = false;
    state.overlay.approvals.delay_answers();
    state.composer.editor.insert_str(text);
    state.composer.slash_selected = 0;
    state.composer.file_popup_selected = 0;
}

pub(crate) fn copy_active_selection(state: &mut TuiState, metrics: &RenderMetrics) -> bool {
    if let Some(sel) = state.viewport.drag_selection.take()
        && let Some(text) = extract_markdown(&metrics.transcript_cache.lines, &sel)
    {
        copy_with_notice(state, None, &text);
        return true;
    }
    if let Some(sel) = state.viewport.screen_selection.take()
        && let Some(buf) = metrics.frame_buffer.as_ref()
        && let Some(text) = extract_screen_text(buf, &sel)
    {
        copy_with_notice(state, None, &text);
        return true;
    }
    false
}
