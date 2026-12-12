use acpc_core::{FusionProfile, TierMode};
use crossterm::event::{KeyCode, KeyEvent};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui_app::input::{FusionApply, UiAction};
use crate::tui_app::overlay_state::{FusionField, FusionOverlay};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    ACCENT, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, TEXT, TEXT_FAINT, TEXT_MUTED, TOOL_COLOR,
    USER_COLOR, WARN_COLOR,
};

pub enum FusionKeyResult {
    Action(UiAction),
    OpenModelSearch,
}

pub fn render_fusion(ov: &FusionOverlay, state: &TuiState) -> (String, Vec<Line<'static>>) {
    let title =
        " Fusion & Model Config · /model /fusion (↑↓ move · ←→ cycle · Enter select · Esc close) "
            .to_owned();
    let mut lines = Vec::new();
    if ov.harnesses.is_empty() {
        lines.push(Line::from(Span::styled(
            "  No harnesses configured yet. Open /harnesses first.",
            Style::default().fg(WARN_COLOR),
        )));
        return (title, lines);
    }

    let pill = |mode: TierMode, label: &str| -> Span<'static> {
        if ov.tier_mode == mode {
            Span::styled(
                format!(" {label} "),
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD),
            )
        } else {
            Span::styled(format!(" {label} "), Style::default().fg(TEXT_MUTED))
        }
    };
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        pill(TierMode::Solo, "1-tier Solo"),
        Span::raw("  "),
        pill(TierMode::TwoTier, "2-tier Fusion (Lead → Worker)"),
        Span::raw("  "),
        pill(TierMode::ThreeTier, "3-tier Fusion (Lead → Mid → Worker)"),
    ]));
    lines.push(Line::raw(""));

    let fields = ov.fields();
    let focused_field = ov.focused_field();
    for field in fields {
        let is_focus = field == focused_field;
        let bg = if is_focus { ROW_FOCUS_BG } else { Color::Reset };
        let marker = if is_focus { "› " } else { "  " };
        match field {
            FusionField::Mode => lines.push(fusion_row(
                marker,
                bg,
                "Topology",
                format!("◀ {} ▶", ov.tier_mode.label()),
                TOOL_COLOR,
                "←→ switch 1/2/3-tier",
            )),
            FusionField::LeadHarness => lines.push(fusion_row(
                marker,
                bg,
                "Lead harness",
                format!("◀ {} ▶", ov.lead_harness),
                TEXT,
                "←→ choose harness",
            )),
            FusionField::LeadModel => {
                let val = if ov.lead_model.is_empty() {
                    "(harness default)".to_owned()
                } else {
                    ov.lead_model.clone()
                };
                let hint = if !state.controls.models.is_empty() && ov.lead_harness == state.harness
                {
                    "type or Enter to search ACP models"
                } else {
                    "type model ID or leave empty for default"
                };
                lines.push(fusion_row(marker, bg, "Lead model", val, USER_COLOR, hint));
            }
            FusionField::MiddleHarness => lines.push(fusion_row(
                marker,
                bg,
                "Middle harness",
                format!("◀ {} ▶", ov.middle_harness),
                TEXT,
                "←→ choose tier-2 harness",
            )),
            FusionField::MiddleModel => {
                let val = if ov.middle_model.is_empty() {
                    "(harness default)".to_owned()
                } else {
                    ov.middle_model.clone()
                };
                lines.push(fusion_row(
                    marker,
                    bg,
                    "Middle model",
                    val,
                    USER_COLOR,
                    "optional ACP model ID",
                ));
            }
            FusionField::WorkerHarness => lines.push(fusion_row(
                marker,
                bg,
                "Worker harness",
                format!("◀ {} ▶", ov.worker_harness),
                TEXT,
                "←→ choose downstream worker",
            )),
            FusionField::WorkerModel => {
                let val = if ov.worker_model.is_empty() {
                    "(harness default)".to_owned()
                } else {
                    ov.worker_model.clone()
                };
                lines.push(fusion_row(
                    marker,
                    bg,
                    "Worker model",
                    val,
                    USER_COLOR,
                    "optional ACP model ID",
                ));
            }
            FusionField::AuthorizeWorkers => {
                let box_str = if ov.allow_automated_workers {
                    "[x] Authorized for automated delegation"
                } else {
                    "[ ] Required: Space/Enter to authorize automated workers"
                };
                lines.push(fusion_row(
                    marker,
                    bg,
                    "Delegation",
                    box_str.to_owned(),
                    if ov.allow_automated_workers {
                        OK_COLOR
                    } else {
                        WARN_COLOR
                    },
                    "Space toggle",
                ));
            }
            FusionField::Profile => {
                let value = if let Some(name) = &ov.saving_profile_name {
                    format!("Save as: {name}▌")
                } else if let Some(prof) = ov.profiles.get(ov.selected_profile) {
                    format!("◀ {} ({}) ▶", prof.name, prof.tier_mode.label())
                } else {
                    "(no saved profiles)".to_owned()
                };
                let hint = if ov.saving_profile_name.is_some() {
                    "Enter save · Esc cancel"
                } else {
                    "←→ pick · Enter load · s save · d del"
                };
                lines.push(fusion_row(marker, bg, "Profile", value, ACCENT, hint));
            }
            FusionField::ApplySave => {
                lines.push(Line::raw(""));
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(
                        " [ Apply & Save as Default ] ",
                        if is_focus {
                            Style::default()
                                .fg(Color::Black)
                                .bg(ACCENT)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(ACCENT)
                        },
                    ),
                ]));
            }
            FusionField::ApplySession => {
                lines.push(Line::from(vec![
                    Span::raw("  "),
                    Span::styled(
                        " [ Apply to This Session Only ] ",
                        if is_focus {
                            Style::default()
                                .fg(Color::Black)
                                .bg(TOOL_COLOR)
                                .add_modifier(Modifier::BOLD)
                        } else {
                            Style::default().fg(TEXT_MUTED)
                        },
                    ),
                ]));
            }
        }
    }

    let flagged = ov.consumer_warning_harnesses();
    if !flagged.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!(
                "  ⚠ Consumer subscription ToS notice: [{}] marked consumer_subscription; verify provider terms.",
                flagged.join(", ")
            ),
            Style::default().fg(WARN_COLOR),
        )));
    }
    if !ov.error.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  {}", ov.error),
            Style::default().fg(ERR_COLOR),
        )));
    }
    (title, lines)
}

pub fn handle_fusion_key(
    ov: &mut FusionOverlay,
    state: &TuiState,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> FusionKeyResult {
    if ov.harnesses.is_empty() {
        return FusionKeyResult::Action(UiAction::None);
    }
    if let Some(name) = &mut ov.saving_profile_name {
        return match key.code {
            KeyCode::Enter => {
                let profile_name = name.trim().to_owned();
                ov.saving_profile_name = None;
                if profile_name.is_empty() {
                    return FusionKeyResult::Action(UiAction::None);
                }
                let profile = FusionProfile {
                    name: profile_name,
                    tier_mode: ov.tier_mode,
                    lead_harness: ov.lead_harness.clone(),
                    lead_model: non_empty(&ov.lead_model),
                    middle_harness: (ov.tier_mode == TierMode::ThreeTier)
                        .then(|| ov.middle_harness.clone()),
                    middle_model: (ov.tier_mode == TierMode::ThreeTier)
                        .then(|| non_empty(&ov.middle_model))
                        .flatten(),
                    worker_harness: (ov.tier_mode != TierMode::Solo)
                        .then(|| ov.worker_harness.clone()),
                    worker_model: (ov.tier_mode != TierMode::Solo)
                        .then(|| non_empty(&ov.worker_model))
                        .flatten(),
                };
                FusionKeyResult::Action(UiAction::SaveFusionProfile(profile))
            }
            KeyCode::Backspace => {
                name.pop();
                FusionKeyResult::Action(UiAction::None)
            }
            KeyCode::Char(ch) => {
                name.push(ch);
                FusionKeyResult::Action(UiAction::None)
            }
            _ => FusionKeyResult::Action(UiAction::None),
        };
    }

    let fields = ov.fields();
    let count = fields.len();
    let focused = ov.focused_field();
    match key.code {
        KeyCode::Up | KeyCode::BackTab => {
            ov.focused = (ov.focused + count - 1) % count;
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Down | KeyCode::Tab => {
            ov.focused = (ov.focused + 1) % count;
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Left => {
            step_fusion_field(ov, focused, -1);
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Right => {
            step_fusion_field(ov, focused, 1);
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Char(' ') if focused == FusionField::AuthorizeWorkers => {
            ov.allow_automated_workers = !ov.allow_automated_workers;
            ov.error.clear();
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Char('s') if focused == FusionField::Profile => {
            ov.saving_profile_name = Some(String::new());
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Char('d') if focused == FusionField::Profile => {
            if let Some(prof) = ov.profiles.get(ov.selected_profile) {
                return FusionKeyResult::Action(UiAction::DeleteFusionProfile(prof.name.clone()));
            }
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Enter => match focused {
            FusionField::Mode => {
                ov.tier_mode = ov.tier_mode.next();
                FusionKeyResult::Action(UiAction::None)
            }
            FusionField::LeadHarness => {
                cycle_harness(&ov.harnesses, &mut ov.lead_harness, 1);
                FusionKeyResult::Action(UiAction::None)
            }
            FusionField::MiddleHarness => {
                cycle_harness(&ov.harnesses, &mut ov.middle_harness, 1);
                FusionKeyResult::Action(UiAction::None)
            }
            FusionField::WorkerHarness => {
                cycle_harness(&ov.harnesses, &mut ov.worker_harness, 1);
                FusionKeyResult::Action(UiAction::None)
            }
            FusionField::LeadModel
                if !state.controls.models.is_empty() && ov.lead_harness == state.harness =>
            {
                FusionKeyResult::OpenModelSearch
            }
            FusionField::AuthorizeWorkers => {
                ov.allow_automated_workers = !ov.allow_automated_workers;
                ov.error.clear();
                FusionKeyResult::Action(UiAction::None)
            }
            FusionField::Profile => {
                if let Some(prof) = ov.profiles.get(ov.selected_profile).cloned() {
                    ov.tier_mode = prof.tier_mode;
                    ov.lead_harness = prof.lead_harness;
                    ov.lead_model = prof.lead_model.unwrap_or_default();
                    if let Some(mid) = prof.middle_harness {
                        ov.middle_harness = mid;
                    }
                    ov.middle_model = prof.middle_model.unwrap_or_default();
                    if let Some(wk) = prof.worker_harness {
                        ov.worker_harness = wk;
                    }
                    ov.worker_model = prof.worker_model.unwrap_or_default();
                }
                FusionKeyResult::Action(UiAction::None)
            }
            FusionField::ApplySave | FusionField::ApplySession => {
                if ov.tier_mode != TierMode::Solo && !ov.allow_automated_workers {
                    ov.error = "Authorize automated downstream workers first.".to_owned();
                    return FusionKeyResult::Action(UiAction::None);
                }
                *keep_overlay = false;
                FusionKeyResult::Action(UiAction::ApplyFusion(FusionApply {
                    tier_mode: ov.tier_mode,
                    lead_harness: ov.lead_harness.clone(),
                    lead_model: non_empty(&ov.lead_model),
                    middle_harness: (ov.tier_mode == TierMode::ThreeTier)
                        .then(|| ov.middle_harness.clone()),
                    middle_model: (ov.tier_mode == TierMode::ThreeTier)
                        .then(|| non_empty(&ov.middle_model))
                        .flatten(),
                    worker_harness: (ov.tier_mode != TierMode::Solo)
                        .then(|| ov.worker_harness.clone()),
                    worker_model: (ov.tier_mode != TierMode::Solo)
                        .then(|| non_empty(&ov.worker_model))
                        .flatten(),
                    allow_automated_workers: ov.allow_automated_workers,
                    save_default: focused == FusionField::ApplySave,
                }))
            }
            _ => {
                ov.focused = (ov.focused + 1) % count;
                FusionKeyResult::Action(UiAction::None)
            }
        },
        KeyCode::Backspace => {
            if let Some(target) = fusion_text_mut(ov, focused) {
                target.pop();
            }
            FusionKeyResult::Action(UiAction::None)
        }
        KeyCode::Char(ch) => {
            if let Some(target) = fusion_text_mut(ov, focused) {
                target.push(ch);
            }
            FusionKeyResult::Action(UiAction::None)
        }
        _ => FusionKeyResult::Action(UiAction::None),
    }
}

fn step_fusion_field(ov: &mut FusionOverlay, field: FusionField, delta: isize) {
    match field {
        FusionField::Mode => {
            ov.tier_mode = match (ov.tier_mode, delta >= 0) {
                (TierMode::Solo, true) => TierMode::TwoTier,
                (TierMode::TwoTier, true) => TierMode::ThreeTier,
                (TierMode::ThreeTier, true) => TierMode::Solo,
                (TierMode::Solo, false) => TierMode::ThreeTier,
                (TierMode::TwoTier, false) => TierMode::Solo,
                (TierMode::ThreeTier, false) => TierMode::TwoTier,
            };
        }
        FusionField::LeadHarness => cycle_harness(&ov.harnesses, &mut ov.lead_harness, delta),
        FusionField::MiddleHarness => cycle_harness(&ov.harnesses, &mut ov.middle_harness, delta),
        FusionField::WorkerHarness => cycle_harness(&ov.harnesses, &mut ov.worker_harness, delta),
        FusionField::AuthorizeWorkers => {
            ov.allow_automated_workers = !ov.allow_automated_workers;
            ov.error.clear();
        }
        FusionField::Profile if !ov.profiles.is_empty() => {
            let len = ov.profiles.len();
            ov.selected_profile = if delta >= 0 {
                (ov.selected_profile + 1) % len
            } else {
                (ov.selected_profile + len - 1) % len
            };
        }
        _ => {}
    }
}

fn fusion_text_mut(ov: &mut FusionOverlay, field: FusionField) -> Option<&mut String> {
    match field {
        FusionField::LeadModel => Some(&mut ov.lead_model),
        FusionField::MiddleModel => Some(&mut ov.middle_model),
        FusionField::WorkerModel => Some(&mut ov.worker_model),
        _ => None,
    }
}

fn cycle_harness(list: &[String], current: &mut String, delta: isize) {
    if list.is_empty() {
        return;
    }
    let idx = list.iter().position(|id| id == current).unwrap_or(0);
    let next = if delta >= 0 {
        (idx + 1) % list.len()
    } else {
        (idx + list.len() - 1) % list.len()
    };
    *current = list[next].clone();
}

fn fusion_row(
    marker: &'static str,
    bg: Color,
    label: &str,
    value: String,
    value_color: Color,
    hint: &str,
) -> Line<'static> {
    Line::from(vec![
        Span::styled(marker, Style::default().fg(ACCENT).bg(bg)),
        Span::styled(
            format!("{label:<16}"),
            Style::default().fg(TEXT_MUTED).bg(bg),
        ),
        Span::styled(
            format!("{value:<28}"),
            Style::default().fg(value_color).bg(bg),
        ),
        Span::styled(hint.to_owned(), Style::default().fg(TEXT_FAINT).bg(bg)),
    ])
}

fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
