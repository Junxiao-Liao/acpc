use std::collections::BTreeMap;

use acpc_core::{Harness, LayeringPolicy, TierMode};
use acpc_protocol::capabilities::ResearchDepth;

use crate::tui_app::clipboard::copy_text;
use crate::tui_app::commands::match_slash_commands;
use crate::tui_app::composer_commands::dispatch_composer_line;
use crate::tui_app::input::{UiAction, hotkey_to_decision};
use crate::tui_app::model_picker_input::{apply_model_picker_choice, resolve_picker_selection};
use crate::tui_app::overlay_state::{
    HarnessForm, HarnessPane, Overlay, SetupStep, TierRow, session_matches,
};
use crate::tui_app::render_approval::approval_choices;
use crate::tui_app::setup_form_input::{submit_form, trigger_form_probe};
use crate::tui_app::setup_input::{
    activate_registry_row, build_fusion_apply, open_model_picker_for_setup_row, open_tier_dropdown,
    start_session_from_setup,
};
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
    match target {
        HitTarget::Composer => {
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
            state.overlay = None;
            UiAction::None
        }
        HitTarget::StatusFusion => UiAction::OpenSetup(SetupStep::Tiers),
        HitTarget::StatusHarnesses => UiAction::OpenSetup(SetupStep::Harnesses),
        HitTarget::StatusModel => UiAction::OpenModelPicker(String::new()),
        HitTarget::StatusWorkers => {
            state.show_workers_pane = !state.show_workers_pane;
            UiAction::None
        }
        HitTarget::StatusCopyMode => UiAction::ToggleCopyMode,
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
            state.scroll_from_bottom = 0;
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
        HitTarget::SetupStep(step_idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                if setup.form.is_some() && setup.step.index() != step_idx {
                    setup.status =
                        "Finish, save, or cancel the harness form before switching tabs."
                            .to_owned();
                    setup.status_is_error = true;
                    return UiAction::None;
                }
                setup.pending_consent = None;
                setup.tier_dropdown = None;
                setup.filtering = false;
                setup.step = SetupStep::from_index(step_idx);
            }
            UiAction::None
        }
        HitTarget::SetupStartSession => {
            if let Some(Overlay::Setup(mut setup)) = state.overlay.take() {
                if setup.configured.is_empty() {
                    state.overlay = Some(Overlay::Setup(setup));
                    return UiAction::None;
                }
                if setup.form.is_some() || setup.pending_consent.is_some() {
                    setup.status =
                        "Finish, save, or cancel the active harness prompt before closing."
                            .to_owned();
                    setup.status_is_error = true;
                    state.overlay = Some(Overlay::Setup(setup));
                    return UiAction::None;
                }
                if setup.first_run {
                    return start_session_from_setup(&setup);
                }
            }
            UiAction::None
        }
        HitTarget::SetupAddCustom => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.active_pane = HarnessPane::Configured;
                setup.left_selected = 0;
                setup.filtering = false;
                setup.form = Some(Box::new(HarnessForm::empty()));
            }
            UiAction::None
        }
        HitTarget::SetupSyncRegistry => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.active_pane = HarnessPane::Configured;
                setup.left_selected = 1;
            }
            UiAction::SyncRegistry
        }
        HitTarget::SetupFilterInput => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(rect) = metrics
                    .hit_map
                    .rect_for_target(&HitTarget::SetupFilterInput)
            {
                setup.active_pane = HarnessPane::Registry;
                setup.filtering = true;
                setup.filter.move_cursor_to_visual_col(
                    rect.width.saturating_sub(13) as usize,
                    col.saturating_sub(rect.x + 13) as usize,
                );
            }
            UiAction::None
        }
        HitTarget::SetupConfiguredRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                let was_selected =
                    setup.active_pane == HarnessPane::Configured && setup.left_selected == idx + 2;
                setup.active_pane = HarnessPane::Configured;
                setup.filtering = false;
                setup.left_selected = idx + 2;
                if (was_selected || is_double)
                    && let Some((id, _)) = setup.configured.get(idx)
                {
                    let id = id.clone();
                    setup.lead_harness = id.clone();
                    return UiAction::SelectDefaultHarness(id);
                }
            }
            UiAction::None
        }
        HitTarget::SetupRegistryRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                let was_selected =
                    setup.active_pane == HarnessPane::Registry && setup.right_selected == idx;
                setup.active_pane = HarnessPane::Registry;
                setup.filtering = false;
                setup.right_selected = idx;
                if was_selected || is_double {
                    return activate_registry_row(setup, idx);
                }
            }
            UiAction::None
        }
        HitTarget::SetupConsentConfirm => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(consent) = setup.pending_consent.take()
            {
                return UiAction::SaveHarness {
                    original_id: None,
                    id: consent.id,
                    harness: Harness {
                        command: consent.command,
                        args: consent.args,
                        env: BTreeMap::new(),
                        login: None,
                        consumer_subscription: false,
                        default_model: None,
                    },
                    discovered_models: Vec::new(),
                    auto_detect: false,
                };
            }
            UiAction::None
        }
        HitTarget::SetupConsentCancel => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.pending_consent = None;
            }
            UiAction::None
        }
        HitTarget::FormField(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                let target_slot = match idx {
                    0 => 0,
                    1 => 1,
                    2 => 3,
                    3 => 4,
                    4 => 5,
                    5 => {
                        form.consumer_subscription = !form.consumer_subscription;
                        6
                    }
                    _ => form.focused,
                };
                let max = form.focus_slots().len().saturating_sub(1);
                form.focused = target_slot.min(max);
                if let Some(rect) = metrics.hit_map.rect_for_target(&HitTarget::FormField(idx)) {
                    let width = rect.width.saturating_sub(24).max(12) as usize;
                    let cursor_col = col.saturating_sub(rect.x + 20) as usize;
                    match idx {
                        0 => form
                            .command_line
                            .move_cursor_to_visual_col(width, cursor_col),
                        1 => form
                            .default_model
                            .move_cursor_to_visual_col(width, cursor_col),
                        2 => form
                            .id_override
                            .move_cursor_to_visual_col(width, cursor_col),
                        3 => form.env.move_cursor_to_visual_col(width, cursor_col),
                        4 => form.login.move_cursor_to_visual_col(width, cursor_col),
                        _ => {}
                    }
                }
            } else if let Some(Overlay::Form(form)) = state.overlay.as_mut()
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
                            crate::tui_app::form_state::FormFieldKind::Enum { .. } => {}
                        }
                    }
                }
            }
            UiAction::None
        }
        HitTarget::FormToggleAdvanced => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                form.show_advanced = !form.show_advanced;
                form.focused = 2;
            }
            UiAction::None
        }
        HitTarget::FormProbeButton => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                return trigger_form_probe(form);
            }
            UiAction::None
        }
        HitTarget::FormSaveButton => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(form) = setup.form.as_mut()
            {
                return submit_form(form);
            }
            UiAction::None
        }
        HitTarget::FormCancelButton => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.form = None;
            }
            UiAction::None
        }
        HitTarget::TierCard(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.tier_mode = match idx {
                    1 => TierMode::TwoTier,
                    2 => TierMode::ThreeTier,
                    _ => TierMode::Solo,
                };
                setup.tier_focused = 0;
                setup.tier_dropdown = None;
                setup.clamp_selections();
            }
            UiAction::None
        }
        HitTarget::FusionRow(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut() {
                setup.tier_focused = idx;
                let rows = setup.tier_rows();
                if let Some(row) = rows.get(idx).copied() {
                    match row {
                        TierRow::LeadHarness | TierRow::MiddleHarness | TierRow::WorkerHarness => {
                            if setup.tier_dropdown.is_some_and(|dd| dd.row == row) {
                                setup.tier_dropdown = None;
                            } else {
                                open_tier_dropdown(setup, row);
                            }
                        }
                        TierRow::LayeringPolicy => {
                            setup.layering_policy = match setup.layering_policy {
                                LayeringPolicy::Encouraged => LayeringPolicy::Coordinator,
                                LayeringPolicy::Coordinator => LayeringPolicy::Encouraged,
                            };
                            setup.tier_dropdown = None;
                        }
                        _ => {
                            setup.tier_dropdown = None;
                        }
                    }
                }
            }
            UiAction::None
        }
        HitTarget::TierDropdownOption(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_mut()
                && let Some(dd) = setup.tier_dropdown.take()
                && let Some((id, _)) = setup.configured.get(idx)
            {
                let chosen = id.clone();
                setup.set_harness_for_tier_row(dd.row, chosen);
            }
            UiAction::None
        }
        HitTarget::FusionAction(kind) => {
            if let Some(Overlay::Setup(mut setup)) = state.overlay.take() {
                setup.tier_dropdown = None;
                let save_default = kind == "save";
                let action = UiAction::ApplyFusion(build_fusion_apply(&setup, save_default));
                state.overlay = Some(Overlay::Setup(setup));
                return action;
            }
            UiAction::None
        }
        HitTarget::ModelSetupRow(idx) => {
            if let Some(Overlay::Setup(mut setup)) = state.overlay.take() {
                setup.model_selected = idx;
                if let Some(mut picker) = open_model_picker_for_setup_row(&setup, idx) {
                    picker.return_to_setup = Some(setup);
                    state.overlay = Some(Overlay::ModelPicker(Box::new(picker)));
                    return UiAction::None;
                }
                state.overlay = Some(Overlay::Setup(setup));
            }
            UiAction::None
        }
        HitTarget::ModelSetupProbe(idx) => {
            if let Some(Overlay::Setup(setup)) = state.overlay.as_ref()
                && let Some((id, harness)) = setup.configured.get(idx)
            {
                return UiAction::ProbeHarness {
                    label: id.clone(),
                    harness_id: Some(id.clone()),
                    harness: harness.clone(),
                    in_form: false,
                };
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
                state.overlay = Some(Overlay::ModelPicker(picker));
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
                    let id = picker.harness_id.clone();
                    state.overlay = Some(Overlay::ModelPicker(picker));
                    return UiAction::ProbeActiveHarnessForPicker(id);
                }
                if kind == "effort" && !picker.effort_options.is_empty() {
                    picker.effort_selected =
                        (picker.effort_selected + 1) % picker.effort_options.len();
                    let value = picker.effort_options[picker.effort_selected].value.clone();
                    state.overlay = Some(Overlay::ModelPicker(picker));
                    return UiAction::SetThoughtLevel(value);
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
    }
}
