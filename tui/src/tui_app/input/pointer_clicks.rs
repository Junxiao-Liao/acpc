use acpc_protocol::elicitation::FormDecision;

use rust_i18n::t;

use crate::strings::{app, bridge};
use crate::tui_app::clipboard::copy_text;
use crate::tui_app::commands::visible_slash_matches;
use crate::tui_app::composer_commands::{dispatch_composer_line, dispatch_slash_selection};
use crate::tui_app::form_input::{activate_question_row, submit_form};
use crate::tui_app::form_state::{FormLayout, QuestionFocus};
use crate::tui_app::input::UiAction;
use crate::tui_app::input_clipboard::hotkey_to_decision;
use crate::tui_app::model_picker_input::{
    apply_model_picker_choice, resolve_picker_selection, sync_model_picker_row_change,
};
use crate::tui_app::overlay_state::{Overlay, session_matches};
use crate::tui_app::render_approval::approval_choices;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::tiers_input::build_fusion_apply;
use crate::tui_app::ui_chrome::HitTarget;

pub fn dispatch_click(
    state: &mut TuiState,
    target: HitTarget,
    is_double: bool,
    metrics: &RenderMetrics,
    col: u16,
    row: u16,
) -> UiAction {
    if crate::tui_app::pointer_tiers_clicks::is_tiers_target(&target) {
        return crate::tui_app::pointer_tiers_clicks::dispatch_tiers_click(state, target);
    }
    if crate::tui_app::pointer_connect_clicks::is_connect_target(&target) {
        return crate::tui_app::pointer_connect_clicks::dispatch_connect_click(
            state, target, is_double, metrics, col,
        );
    }
    if matches!(state.overlay.overlay, Some(Overlay::Connect(_)))
        && matches!(
            target,
            HitTarget::FormField(_)
                | HitTarget::FormToggleAdvanced
                | HitTarget::FormProbeButton
                | HitTarget::FormSaveButton
                | HitTarget::FormCancelButton
        )
        && let Some(action) = crate::tui_app::pointer_connect_clicks::dispatch_connect_form_click(
            state,
            target.clone(),
            metrics,
            col,
        )
    {
        return action;
    }
    match target {
        HitTarget::Composer => {
            state.unfocus_workers();
            if state.streaming.focused_tool_card.take().is_some() {
                state.bump_transcript();
            }
            let area = metrics.composer_area;
            state.composer.editor.move_to_visual_position(
                area.width as usize,
                area.height as usize,
                row.saturating_sub(area.y) as usize,
                col.saturating_sub(area.x) as usize,
            );
            UiAction::None
        }
        HitTarget::ToastDismiss => {
            state.notifications.toast = None;
            UiAction::None
        }
        HitTarget::CloseOverlay => {
            if let Some(Overlay::Connect(connect)) = &state.overlay.overlay
                && connect.first_run
                && connect.configured.is_empty()
            {
                return UiAction::Quit;
            }
            if let Some(Overlay::ModelPicker(mut picker)) = state.overlay.overlay.take() {
                if let Some(return_overlay) = picker.return_overlay.take() {
                    state.overlay.overlay = Some(*return_overlay);
                }
                return UiAction::None;
            }
            if matches!(state.overlay.overlay, Some(Overlay::Tiers(_)))
                && let Some(Overlay::Tiers(screen)) = state.overlay.overlay.take()
            {
                if screen.dirty() {
                    return UiAction::ApplyFusion(build_fusion_apply(
                        &screen,
                        state.session.session_connected,
                    ));
                }
                return UiAction::None;
            }
            if matches!(state.overlay.overlay, Some(Overlay::Form(_))) {
                state.overlay.form_minimized = true;
            }
            state.overlay.overlay = None;
            UiAction::None
        }
        HitTarget::StatusFusion => UiAction::OpenTiers,
        HitTarget::StatusHarnesses => UiAction::OpenConnect,
        HitTarget::StatusModel => UiAction::OpenTiers,
        HitTarget::StatusMode => UiAction::OpenModePicker,
        HitTarget::StatusWorkers => {
            state.toggle_workers_focus();
            UiAction::None
        }
        HitTarget::StatusHelp => {
            state.overlay.overlay = Some(Overlay::Help { scroll: 0 });
            UiAction::None
        }
        HitTarget::StatusForm => UiAction::OpenFormOverlay,
        HitTarget::StatusScrollBottom => {
            if state.session.session_history.truncated_newer {
                return UiAction::JumpLatestHistory;
            }
            state.scroll_transcript_bottom();
            UiAction::None
        }
        HitTarget::WelcomeAction(cmd) => dispatch_composer_line(state, cmd),
        HitTarget::TranscriptFold(key) => {
            toggle_thought_fold(state, key);
            state.bump_transcript();
            UiAction::None
        }
        HitTarget::StreamingThought(key) => {
            if !state.streaming.expanded_streaming_thoughts.remove(&key) {
                state.streaming.expanded_streaming_thoughts.insert(key);
            }
            state.bump_transcript();
            UiAction::None
        }
        HitTarget::ToolCard(key) => {
            if !state.streaming.expanded_tool_cards.remove(&key) {
                state.streaming.expanded_tool_cards.insert(key.clone());
            }
            state.streaming.focused_tool_card = Some(key);
            state.bump_transcript();
            UiAction::None
        }
        HitTarget::WorkerInspector(session_id) => {
            if let Some(worker) = state.worker_key_for_session(&session_id) {
                state.overlay.overlay = Some(Overlay::WorkerInspector { worker, scroll: 0 });
            }
            UiAction::None
        }
        HitTarget::CopyCodeBlock(idx) => {
            if let Some(code) = metrics.transcript_cache.code_blocks.get(idx) {
                let _ = copy_text(code);
                let lines = code.lines().count().max(1);
                state.set_toast(
                    t!(app::COPIED_CODE, lines = lines).into_owned(),
                    ToastKind::Success,
                );
            }
            UiAction::None
        }
        HitTarget::SlashItem(idx) => {
            let matches = visible_slash_matches(
                state.composer.editor.text(),
                &state.session.controls,
                &state.session.harness,
                state.composer.slash_popup_dismissed.as_deref(),
            );
            if let Some(chosen) = matches.get(idx) {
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
            UiAction::None
        }
        HitTarget::FileCompletion(idx) => {
            let Some(token) = crate::tui_app::file_completion::at_token_at_cursor(
                state.composer.editor.text(),
                state.composer.editor.cursor(),
            ) else {
                return UiAction::None;
            };
            let Some(index) = state.composer.file_index.clone() else {
                return UiAction::None;
            };
            let candidates = crate::tui_app::file_completion::match_files(&token.query, &index, 8);
            if let Some(candidate) = candidates.get(idx)
                && let Some((text, cursor)) = crate::tui_app::file_completion::accept_completion(
                    state.composer.editor.text(),
                    state.composer.editor.cursor(),
                    &candidate.path,
                )
            {
                state.composer.editor.set_text(text);
                state.composer.editor.set_cursor(cursor);
                state.composer.file_popup_selected = 0;
            }
            UiAction::None
        }
        HitTarget::ApprovalChoice(idx) => {
            if state.approval_in_grace() {
                return UiAction::None;
            }
            if let Some(card) = state.overlay.pending_permissions.first() {
                let choices = approval_choices(card);
                if let Some((hotkey, _)) = choices.get(idx) {
                    return UiAction::ResolvePermission(
                        card.decision_id,
                        hotkey_to_decision(hotkey),
                    );
                }
            }
            UiAction::None
        }
        HitTarget::PickerRow(idx) => match state.overlay.overlay.take() {
            Some(Overlay::ModelPicker(mut picker)) => {
                let was_sel = picker.selected == idx;
                picker.selected = idx;
                if was_sel || is_double {
                    let mut keep = true;
                    if let Some(chosen) = resolve_picker_selection(&picker) {
                        let action = apply_model_picker_choice(&mut picker, chosen, &mut keep);
                        if !keep && let Some(return_overlay) = picker.return_overlay.take() {
                            state.overlay.overlay = Some(*return_overlay);
                        }
                        return action;
                    }
                }
                let action = sync_model_picker_row_change(&mut picker);
                state.overlay.overlay = Some(Overlay::ModelPicker(picker));
                action
            }
            Some(Overlay::ModePicker {
                modes,
                native,
                selected,
                scroll,
            }) => {
                if (selected == idx || is_double)
                    && let Some(choice) = modes.get(idx)
                {
                    return UiAction::SetMode(choice.value.clone());
                }
                let next_selected = idx.min(modes.len().saturating_sub(1));
                state.overlay.overlay = Some(Overlay::ModePicker {
                    modes,
                    native,
                    selected: next_selected,
                    scroll,
                });
                UiAction::None
            }
            Some(Overlay::Sessions {
                sessions,
                selected,
                scroll,
                query,
            }) => {
                let visible = sessions
                    .iter()
                    .filter(|item| session_matches(item, query.value()))
                    .count()
                    + 1;
                if idx < visible && (selected == idx || is_double) {
                    if idx == 0 {
                        return UiAction::NewSession;
                    }
                    if let Some(item) = sessions
                        .iter()
                        .filter(|item| session_matches(item, query.value()))
                        .nth(idx - 1)
                    {
                        return UiAction::ResumeSession(item.id);
                    }
                }
                state.overlay.overlay = Some(Overlay::Sessions {
                    sessions,
                    selected: idx.min(visible.saturating_sub(1)),
                    scroll,
                    query,
                });
                UiAction::None
            }
            other => {
                state.overlay.overlay = other;
                UiAction::None
            }
        },
        HitTarget::PickerAction(kind) => {
            if let Some(Overlay::ModelPicker(mut picker)) = state.overlay.overlay.take() {
                if kind == "probe" {
                    if matches!(
                        picker.target,
                        crate::tui_app::overlay_state::ModelPickerTarget::FormDefaultModel
                    ) {
                        state.overlay.overlay = Some(Overlay::ModelPicker(picker));
                        return UiAction::None;
                    }
                    let id = picker.harness_id.clone();
                    let model_id = picker.highlighted_model_id();
                    picker.loading = true;
                    picker.probing_model = model_id.clone();
                    state.overlay.overlay = Some(Overlay::ModelPicker(picker));
                    return UiAction::ProbeActiveHarnessForPicker {
                        harness_id: id,
                        model_id,
                    };
                }
                if kind == "effort" && !picker.effort_options.is_empty() {
                    picker.effort_selected =
                        (picker.effort_selected + 1) % picker.effort_options.len();
                    if let (Some(model_id), Some(effort)) = (
                        picker.highlighted_model_id(),
                        picker
                            .effort_options
                            .get(picker.effort_selected)
                            .map(|choice| choice.value.clone()),
                    ) {
                        picker.model_efforts.insert(model_id, effort);
                    }
                }
                state.overlay.overlay = Some(Overlay::ModelPicker(picker));
            }
            UiAction::None
        }
        HitTarget::PickerSearchInput => {
            if let Some(rect) = metrics
                .hit_map
                .rect_for_target(&HitTarget::PickerSearchInput)
            {
                match state.overlay.overlay.as_mut() {
                    Some(Overlay::ModelPicker(picker)) => picker.query.move_cursor_to_visual_col(
                        rect.width.saturating_sub(18) as usize,
                        col.saturating_sub(rect.x + 9) as usize,
                    ),
                    Some(Overlay::Sessions { query, .. }) => query.move_cursor_to_visual_col(
                        rect.width.saturating_sub(14) as usize,
                        col.saturating_sub(rect.x + 10) as usize,
                    ),
                    _ => {}
                }
            }
            UiAction::None
        }
        HitTarget::BridgeField(idx) => {
            if let Some(Overlay::Bridge(ov)) = state.overlay.overlay.as_mut() {
                ov.focused = idx;
                if let Some(rect) = metrics
                    .hit_map
                    .rect_for_target(&HitTarget::BridgeField(idx))
                {
                    let input = if idx == 0 {
                        &mut ov.origin
                    } else {
                        &mut ov.token
                    };
                    input.move_cursor_to_visual_col(
                        rect.width.saturating_sub(20) as usize,
                        col.saturating_sub(rect.x + 16) as usize,
                    );
                }
            }
            UiAction::None
        }
        HitTarget::FormField(idx) => {
            if let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut()
                && idx < form.fields.len()
            {
                form.selected = idx;
                if let Some(rect) = metrics.hit_map.rect_for_target(&HitTarget::FormField(idx)) {
                    let width = rect.width.saturating_sub(24).max(8) as usize;
                    let cursor_col = col.saturating_sub(rect.x + 20) as usize;
                    if let Some(field) = form.fields.get_mut(idx) {
                        match &mut field.kind {
                            crate::tui_app::form_state::FormFieldKind::Text(input)
                            | crate::tui_app::form_state::FormFieldKind::Number {
                                text: input,
                                ..
                            } => input.move_cursor_to_visual_col(width, cursor_col),
                            crate::tui_app::form_state::FormFieldKind::Boolean(value) => {
                                *value = !*value;
                            }
                            crate::tui_app::form_state::FormFieldKind::Enum {
                                options,
                                selected,
                            } if !options.is_empty() => {
                                *selected = (*selected + 1) % options.len();
                            }
                            crate::tui_app::form_state::FormFieldKind::MultiSelect {
                                checked,
                                cursor,
                                ..
                            } => {
                                if let Some(slot) = checked.get_mut(*cursor) {
                                    *slot = !*slot;
                                }
                            }
                            crate::tui_app::form_state::FormFieldKind::Enum { .. } => {}
                        }
                    }
                }
            }
            UiAction::None
        }
        HitTarget::FormTab(idx) => {
            if let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut()
                && let FormLayout::Questions(qform) = &mut form.layout
            {
                qform.go_to_tab(idx);
            }
            UiAction::None
        }
        HitTarget::FormOption(idx) => {
            if let Some(Overlay::Form(mut form)) = state.overlay.overlay.take() {
                let in_grace = form.in_grace();
                let action = activate_question_row(&mut form, state, idx, in_grace);
                state.overlay.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::FormNote => {
            if let Some(Overlay::Form(form)) = state.overlay.overlay.as_mut()
                && let FormLayout::Questions(qform) = &mut form.layout
            {
                qform.focus = QuestionFocus::Note;
            }
            UiAction::None
        }
        HitTarget::FormSubmit => {
            if let Some(Overlay::Form(mut form)) = state.overlay.overlay.take() {
                let action = submit_form(&mut form, state);
                state.overlay.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::FormDecline => {
            if let Some(Overlay::Form(mut form)) = state.overlay.overlay.take() {
                form.resolving = true;
                let action = UiAction::ResolveForm(form.decision_id, FormDecision::Decline);
                state.overlay.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::FormCancel => {
            if let Some(Overlay::Form(mut form)) = state.overlay.overlay.take() {
                form.resolving = true;
                let action = UiAction::ResolveForm(form.decision_id, FormDecision::Cancel);
                state.overlay.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::BridgeSubmit => {
            if let Some(Overlay::Bridge(ov)) = state.overlay.overlay.take() {
                if !ov.inputs_valid() {
                    let mut ov = ov;
                    ov.error = t!(bridge::INPUTS_REQUIRED).into_owned();
                    state.overlay.overlay = Some(Overlay::Bridge(ov));
                    return UiAction::None;
                }
                return UiAction::EnableBridge {
                    origin: ov.origin.value().trim().to_owned(),
                    token: ov.resolved_token(),
                };
            }
            UiAction::None
        }
        HitTarget::BridgeSecondary => {
            if let Some(Overlay::Bridge(ov)) = state.overlay.overlay.take() {
                return if ov.enabled {
                    UiAction::DisableBridge
                } else {
                    UiAction::ClearBridge
                };
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn toggle_thought_fold(state: &mut TuiState, key: usize) {
    let Some(crate::tui_app::state::TranscriptItem::Thought { actor, .. }) =
        state.streaming.transcript.get(key)
    else {
        return;
    };
    let actor = actor.clone();
    let same_actor = |item: &crate::tui_app::state::TranscriptItem| {
        matches!(
            item,
            crate::tui_app::state::TranscriptItem::Thought { actor: item_actor, .. }
                if item_actor == &actor
        )
    };
    let mut start = key;
    while start > 0 && same_actor(&state.streaming.transcript[start - 1]) {
        start -= 1;
    }
    let mut end = key + 1;
    while end < state.streaming.transcript.len() && same_actor(&state.streaming.transcript[end]) {
        end += 1;
    }
    if (start..end).any(|index| state.streaming.expanded_transcript_folds.contains(&index)) {
        for index in start..end {
            state.streaming.expanded_transcript_folds.remove(&index);
        }
    } else {
        for index in start..end {
            state.streaming.expanded_transcript_folds.insert(index);
        }
    }
}
