use acpc_protocol::capabilities::ResearchDepth;
use acpc_protocol::elicitation::FormDecision;

use crate::tui_app::clipboard::copy_text;
use crate::tui_app::commands::match_slash_commands;
use crate::tui_app::composer_commands::dispatch_composer_line;
use crate::tui_app::form_input::activate_question_row;
use crate::tui_app::form_state::{FormLayout, QuestionFocus};
use crate::tui_app::input::UiAction;
use crate::tui_app::input_clipboard::hotkey_to_decision;
use crate::tui_app::model_picker_input::{
    apply_model_picker_choice, resolve_picker_selection, sync_model_picker_row_change,
};
use crate::tui_app::overlay_state::{Overlay, SetupStep, session_matches};
use crate::tui_app::render_approval::approval_choices;
use crate::tui_app::state::{RenderMetrics, ToastKind, TuiState};
use crate::tui_app::ui_chrome::HitTarget;

pub fn dispatch_click(
    state: &mut TuiState,
    target: HitTarget,
    is_double: bool,
    metrics: &RenderMetrics,
    col: u16,
    row: u16,
) -> UiAction {
    if crate::tui_app::pointer_setup_clicks::is_setup_target(&target) {
        return crate::tui_app::pointer_setup_clicks::dispatch_setup_click(
            state, target, is_double, metrics, col,
        );
    }
    match target {
        HitTarget::Composer => {
            state.workers_focused = false;
            let area = metrics.composer_area;
            state.editor.move_to_visual_position(
                area.width as usize,
                area.height as usize,
                row.saturating_sub(area.y) as usize,
                col.saturating_sub(area.x) as usize,
            );
            UiAction::None
        }
        HitTarget::ToastDismiss => {
            state.toast = None;
            UiAction::None
        }
        HitTarget::CloseOverlay => {
            if let Some(Overlay::Setup(setup)) = &state.overlay
                && setup.first_run
                && setup.configured.is_empty()
            {
                return UiAction::Quit;
            }
            if let Some(Overlay::ModelPicker(mut picker)) = state.overlay.take() {
                if let Some(setup) = picker.return_to_setup.take() {
                    state.overlay = Some(Overlay::Setup(setup));
                }
                return UiAction::None;
            }
            if matches!(state.overlay, Some(Overlay::Form(_))) {
                state.form_minimized = true;
            }
            state.overlay = None;
            UiAction::None
        }
        HitTarget::StatusFusion => UiAction::OpenSetup(SetupStep::Tiers),
        HitTarget::StatusHarnesses => UiAction::OpenSetup(SetupStep::Harnesses),
        HitTarget::StatusModel => UiAction::OpenModelPicker(String::new()),
        HitTarget::StatusMode => UiAction::OpenModePicker,
        HitTarget::StatusWorkers => {
            state.toggle_workers_pane();
            UiAction::None
        }
        HitTarget::StatusHelp => {
            state.overlay = Some(Overlay::Help { scroll: 0 });
            UiAction::None
        }
        HitTarget::StatusConnect => UiAction::Connect,
        HitTarget::StatusForm => UiAction::OpenFormOverlay,
        HitTarget::NewSession => {
            state.overlay = None;
            UiAction::NewSession
        }
        HitTarget::StatusScrollBottom => {
            if state.session_history.truncated_newer {
                return UiAction::JumpLatestHistory;
            }
            state.scroll_transcript_bottom();
            UiAction::None
        }
        HitTarget::WelcomeAction(cmd) => dispatch_composer_line(state, cmd),
        HitTarget::TranscriptFold(key) => {
            if !state.expanded_transcript_folds.remove(&key) {
                state.expanded_transcript_folds.insert(key);
            }
            state.bump_transcript();
            UiAction::None
        }
        HitTarget::WorkerInspector(session_id) => {
            if let Some(worker) = state.worker_key_for_session(&session_id) {
                state.overlay = Some(Overlay::WorkerInspector { worker, scroll: 0 });
            }
            UiAction::None
        }
        HitTarget::CopyCodeBlock(idx) => {
            if let Some(code) = metrics.transcript_cache.code_blocks.get(idx) {
                let _ = copy_text(code);
                let lines = code.lines().count().max(1);
                state.set_toast(format!("Copied code ({lines} line(s))"), ToastKind::Success);
            }
            UiAction::None
        }
        HitTarget::SlashItem(idx) => {
            let matches = match_slash_commands(state.editor.text());
            if let Some(cmd) = matches.get(idx) {
                let name = cmd.name;
                state.editor.clear();
                state.slash_selected = 0;
                return dispatch_composer_line(state, name);
            }
            UiAction::None
        }
        HitTarget::ApprovalChoice(idx) => {
            if state.approval_in_grace() {
                return UiAction::None;
            }
            if let Some(card) = state.pending_permissions.first() {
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
        HitTarget::PickerRow(idx) => match state.overlay.take() {
            Some(Overlay::FirstRun { .. }) => match idx {
                0 => UiAction::OpenQuickCommand,
                1 => UiAction::OpenQuickRegistry,
                _ => UiAction::OpenSetup(SetupStep::Harnesses),
            },
            Some(Overlay::ModelPicker(mut picker)) => {
                let was_sel = picker.selected == idx;
                picker.selected = idx;
                if was_sel || is_double {
                    let mut keep = true;
                    if let Some(chosen) = resolve_picker_selection(&picker) {
                        let action =
                            apply_model_picker_choice(&mut picker, chosen, false, &mut keep);
                        if !keep && let Some(setup) = picker.return_to_setup.take() {
                            state.overlay = Some(Overlay::Setup(setup));
                        }
                        return action;
                    }
                }
                let action = sync_model_picker_row_change(&mut picker);
                state.overlay = Some(Overlay::ModelPicker(picker));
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
                state.overlay = Some(Overlay::ModePicker {
                    modes,
                    native,
                    selected: next_selected,
                    scroll,
                });
                UiAction::None
            }
            Some(Overlay::TierPicker {
                command,
                rows,
                selected,
                scroll,
            }) => {
                if (selected == idx || is_double)
                    && let Some(row) = rows.get(idx)
                {
                    let tier = row.tier;
                    return match &command {
                        crate::tui_app::overlay_state::TierCommand::Model { query } => {
                            UiAction::OpenTierModelPicker {
                                tier,
                                query: query.clone(),
                            }
                        }
                        crate::tui_app::overlay_state::TierCommand::Effort { level } => {
                            UiAction::OpenTierEffortPicker {
                                tier,
                                typed: level.clone(),
                            }
                        }
                    };
                }
                let next_selected = idx.min(rows.len().saturating_sub(1));
                state.overlay = Some(Overlay::TierPicker {
                    command,
                    rows,
                    selected: next_selected,
                    scroll,
                });
                UiAction::None
            }
            Some(Overlay::EffortPicker {
                tier,
                harness_id,
                model_id,
                options,
                selected,
                scroll,
            }) => {
                if (selected == idx || is_double)
                    && let Some(choice) = options.get(idx)
                {
                    return UiAction::SetTierEffort {
                        tier,
                        harness_id: harness_id.clone(),
                        model_id: model_id.clone(),
                        level: choice.value.clone(),
                    };
                }
                let next_selected = idx.min(options.len().saturating_sub(1));
                state.overlay = Some(Overlay::EffortPicker {
                    tier,
                    harness_id,
                    model_id,
                    options,
                    selected: next_selected,
                    scroll,
                });
                UiAction::None
            }
            Some(Overlay::SwitchHarness {
                harnesses,
                selected,
                scroll,
            }) => {
                if (selected == idx || is_double)
                    && let Some(target) = harnesses.get(idx)
                {
                    return UiAction::SwitchHarness(target.clone());
                }
                state.overlay = Some(Overlay::SwitchHarness {
                    harnesses,
                    selected: idx,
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
                    .count();
                if idx < visible
                    && (selected == idx || is_double)
                    && let Some(item) = sessions
                        .iter()
                        .filter(|item| session_matches(item, query.value()))
                        .nth(idx)
                {
                    return UiAction::ResumeSession(item.id);
                }
                state.overlay = Some(Overlay::Sessions {
                    sessions,
                    selected: idx.min(visible.saturating_sub(1)),
                    scroll,
                    query,
                });
                UiAction::None
            }
            other => {
                state.overlay = other;
                UiAction::None
            }
        },
        HitTarget::PickerAction(kind) => {
            if let Some(Overlay::ModelPicker(mut picker)) = state.overlay.take() {
                if kind == "probe" {
                    if matches!(
                        picker.target,
                        crate::tui_app::overlay_state::ModelPickerTarget::FormDefaultModel
                    ) {
                        state.overlay = Some(Overlay::ModelPicker(picker));
                        return UiAction::None;
                    }
                    let id = picker.harness_id.clone();
                    let model_id = picker.highlighted_model_id();
                    picker.loading = true;
                    picker.probing_model = model_id.clone();
                    state.overlay = Some(Overlay::ModelPicker(picker));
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
                if kind == "save_default"
                    && let Some(chosen) = resolve_picker_selection(&picker)
                {
                    let mut keep = true;
                    let action = apply_model_picker_choice(&mut picker, chosen, true, &mut keep);
                    if !keep && let Some(setup) = picker.return_to_setup.take() {
                        state.overlay = Some(Overlay::Setup(setup));
                    }
                    return action;
                }
                state.overlay = Some(Overlay::ModelPicker(picker));
            }
            UiAction::None
        }
        HitTarget::PickerSearchInput => {
            if let Some(rect) = metrics
                .hit_map
                .rect_for_target(&HitTarget::PickerSearchInput)
            {
                match state.overlay.as_mut() {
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
        HitTarget::ResearchTopic => {
            if let Some(Overlay::Research { topic, focused, .. }) = state.overlay.as_mut()
                && let Some(rect) = metrics.hit_map.rect_for_target(&HitTarget::ResearchTopic)
            {
                *focused = 1;
                topic.move_cursor_to_visual_col(
                    rect.width.saturating_sub(20) as usize,
                    col.saturating_sub(rect.x + 16) as usize,
                );
            }
            UiAction::None
        }
        HitTarget::ResearchDepth => {
            if let Some(Overlay::Research { depth, focused, .. }) = state.overlay.as_mut() {
                *focused = 0;
                *depth = match depth {
                    ResearchDepth::Quick => ResearchDepth::Standard,
                    ResearchDepth::Standard => ResearchDepth::Deep,
                    ResearchDepth::Deep => ResearchDepth::Quick,
                };
            }
            UiAction::None
        }
        HitTarget::BridgeField(idx) => {
            if let Some(Overlay::Bridge(ov)) = state.overlay.as_mut() {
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
        HitTarget::FormTab(idx) => {
            if let Some(Overlay::Form(form)) = state.overlay.as_mut()
                && let FormLayout::Questions(qform) = &mut form.layout
            {
                qform.go_to_tab(idx);
            }
            UiAction::None
        }
        HitTarget::FormOption(idx) => {
            if let Some(Overlay::Form(mut form)) = state.overlay.take() {
                let in_grace = form.in_grace();
                let action = activate_question_row(&mut form, state, idx, in_grace);
                state.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::FormNote => {
            if let Some(Overlay::Form(form)) = state.overlay.as_mut()
                && let FormLayout::Questions(qform) = &mut form.layout
            {
                qform.focus = QuestionFocus::Note;
            }
            UiAction::None
        }
        HitTarget::FormSubmit => {
            if let Some(Overlay::Form(mut form)) = state.overlay.take() {
                let action = match form.build_answer() {
                    Ok((content, notes)) => {
                        form.resolving = true;
                        UiAction::ResolveForm(
                            form.decision_id,
                            FormDecision::Accept {
                                content,
                                notes: if notes.is_empty() { None } else { Some(notes) },
                            },
                        )
                    }
                    Err(message) => {
                        form.error = message.clone();
                        state.notice = message;
                        UiAction::None
                    }
                };
                state.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::FormDecline => {
            if let Some(Overlay::Form(mut form)) = state.overlay.take() {
                form.resolving = true;
                let action = UiAction::ResolveForm(form.decision_id, FormDecision::Decline);
                state.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::FormCancel => {
            if let Some(Overlay::Form(mut form)) = state.overlay.take() {
                form.resolving = true;
                let action = UiAction::ResolveForm(form.decision_id, FormDecision::Cancel);
                state.overlay = Some(Overlay::Form(form));
                return action;
            }
            UiAction::None
        }
        HitTarget::BridgeSubmit => {
            if let Some(Overlay::Bridge(ov)) = state.overlay.take() {
                if ov.connected {
                    return UiAction::DisconnectBridge;
                }
                if ov.origin.value().trim().is_empty() || ov.token.value().trim().is_empty() {
                    let mut ov = ov;
                    ov.error = "Host URL and JWT token are required.".to_owned();
                    state.overlay = Some(Overlay::Bridge(ov));
                    return UiAction::None;
                }
                return UiAction::ConnectBridge {
                    origin: ov.origin.value().trim().to_owned(),
                    token: ov.token.value().trim().to_owned(),
                };
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}
