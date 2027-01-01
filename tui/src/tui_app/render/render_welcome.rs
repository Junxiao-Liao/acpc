use acpc_core::TierCandidate;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Paragraph};
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use crate::strings::app;
use crate::tui_app::render::{keep_end, short_model_id, truncate_width};
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{
    accent_style, border_color, surface_bg, text_color, text_faint_color, text_muted_style,
    text_strong_style,
};
use crate::tui_app::ui_chrome::{HitMap, HitTarget};

const QUICK_ACTIONS: [(&str, &str); 4] = [
    ("/connect", app::WELCOME_ACTION_CONNECT),
    ("/tiers", app::WELCOME_ACTION_TIERS),
    ("/resume", app::WELCOME_ACTION_RESUME),
    ("/help", app::WELCOME_ACTION_HELP),
];
const MAX_CARD_WIDTH: u16 = 74;
const WIDE_TWO_COLUMN_WIDTH: u16 = 72;
const MAX_CANDIDATE_LINES: usize = 3;

struct CardLayout {
    width: usize,
    label_width: usize,
    two_columns: bool,
    bordered: bool,
    bg_style: Style,
}

enum CardRow {
    Header,
    Rule,
    NoHarness,
    Roster {
        label: String,
        segments: Vec<(String, HitTarget, Style)>,
    },
    Actions(Vec<usize>),
}

pub(super) fn render_welcome(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    hit_map: &mut HitMap,
) {
    if area.width < 12 || area.height == 0 {
        return;
    }
    let wide = area.width >= WIDE_TWO_COLUMN_WIDTH;
    let card_width = if wide {
        area.width.saturating_sub(4).clamp(24, MAX_CARD_WIDTH)
    } else {
        area.width.saturating_sub(2).max(12).min(area.width)
    };
    let show_border_default = card_width >= 20 && area.height >= 8;
    let side_pad = usize::from(show_border_default) * 2;
    let inner_width = usize::from(card_width).saturating_sub(side_pad).max(8);
    let two_columns = wide && actions_fit_two_columns(inner_width);
    let compact = area.height < 18 || !wide;

    let mut rows = build_card_rows(state, inner_width, two_columns, compact);
    let mut show_border = show_border_default;
    let full_height = |rows: &[CardRow], bordered: bool| rows.len() + usize::from(bordered) * 2;
    if full_height(&rows, show_border) > usize::from(area.height) {
        rows.retain(|row| !matches!(row, CardRow::Rule));
    }
    if full_height(&rows, show_border) > usize::from(area.height) {
        show_border = false;
    }
    while full_height(&rows, show_border) > usize::from(area.height)
        && let Some(pos) = rows
            .iter()
            .position(|row| matches!(row, CardRow::Roster { .. }))
    {
        rows.remove(pos);
    }
    let shown_rows = rows
        .len()
        .min(usize::from(area.height).saturating_sub(usize::from(show_border) * 2));
    let card_height = (shown_rows + usize::from(show_border) * 2) as u16;
    let card_x = area.x + area.width.saturating_sub(card_width) / 2;
    let card_y = area.y + area.height.saturating_sub(card_height) / 2;
    let card_area = Rect::new(card_x, card_y, card_width, card_height).intersection(area);

    let inner = if show_border {
        let border_style = Style::default()
            .fg(border_color())
            .bg(crate::tui_app::theme::canvas_bg());
        let block = Block::default()
            .borders(Borders::ALL)
            .border_type(BorderType::Rounded)
            .style(Style::default().bg(surface_bg()))
            .border_style(border_style);
        frame.render_widget(block, card_area);
        Rect::new(
            card_area.x.saturating_add(2),
            card_area.y.saturating_add(1),
            card_area.width.saturating_sub(4),
            card_area.height.saturating_sub(2),
        )
    } else {
        card_area
    };
    let bg = if show_border {
        surface_bg()
    } else {
        crate::tui_app::theme::canvas_bg()
    };
    let layout = CardLayout {
        width: usize::from(inner.width),
        label_width: roster_label_width(&rows),
        two_columns,
        bordered: show_border,
        bg_style: Style::default().bg(bg),
    };
    for (row_index, row) in rows.into_iter().take(usize::from(inner.height)).enumerate() {
        let row_area = if show_border && matches!(row, CardRow::Rule) {
            Rect::new(card_area.x, inner.y + row_index as u16, card_area.width, 1)
        } else {
            Rect::new(inner.x, inner.y + row_index as u16, inner.width, 1)
        };
        render_card_row(frame, row_area, row, state, &layout, hit_map);
    }
}

fn build_card_rows(
    state: &TuiState,
    inner_width: usize,
    two_columns: bool,
    compact: bool,
) -> Vec<CardRow> {
    let mut rows = vec![CardRow::Header, CardRow::Rule];
    let roster = build_roster_rows(state, inner_width, compact);
    if roster.is_empty() {
        rows.push(CardRow::NoHarness);
    } else {
        rows.extend(roster);
    }
    rows.push(CardRow::Rule);
    if two_columns {
        rows.push(CardRow::Actions(vec![0, 2]));
        rows.push(CardRow::Actions(vec![1, 3]));
    } else {
        for index in 0..QUICK_ACTIONS.len() {
            rows.push(CardRow::Actions(vec![index]));
        }
    }
    rows
}

fn build_roster_rows(state: &TuiState, inner_width: usize, compact: bool) -> Vec<CardRow> {
    let setup = state.session.cached_setup.as_ref();
    let harness = Some(state.session.harness.as_str())
        .filter(|harness| !harness.is_empty())
        .or_else(|| setup?.settings.lead_harness.as_deref())
        .filter(|harness| !harness.is_empty());
    let Some(harness) = harness else {
        return Vec::new();
    };
    let controls = &state.session.controls;
    let model = controls
        .current_model
        .as_deref()
        .filter(|model| !model.is_empty())
        .or_else(|| setup?.lead_model(harness));
    let effort = controls
        .thought_level_option()
        .and_then(|option| option.current_value_str())
        .filter(|effort| !effort.is_empty())
        .or_else(|| setup?.lead_effort(harness));
    let mut lead_segments = vec![(
        harness.to_owned(),
        HitTarget::StatusHarnesses,
        text_strong_style(),
    )];
    if let Some(model_text) = format_model_and_effort(model, effort) {
        lead_segments.push((
            format!("/{model_text}"),
            HitTarget::StatusModel,
            text_muted_style(),
        ));
    }
    let mut rows = vec![CardRow::Roster {
        label: t!(app::LEAD_LABEL).into_owned(),
        segments: lead_segments,
    }];
    let [middle, workers] = state.session.delegated_candidates();
    let label_width = t!(app::LEAD_LABEL)
        .width()
        .max(t!(app::WELCOME_MIDDLE_LABEL).width())
        .max(t!(app::WELCOME_WORKERS_LABEL).width())
        + 2;
    let value_width = inner_width.saturating_sub(label_width).max(8);
    for (label_key, candidates) in [
        (app::WELCOME_MIDDLE_LABEL, middle),
        (app::WELCOME_WORKERS_LABEL, workers),
    ] {
        if candidates.is_empty() {
            continue;
        }
        let label = t!(label_key).into_owned();
        let entries: Vec<String> = candidates.iter().map(format_candidate).collect();
        let lines = wrap_roster_entries(&entries, value_width, compact);
        for (index, value) in lines.into_iter().enumerate() {
            rows.push(CardRow::Roster {
                label: if index == 0 {
                    label.clone()
                } else {
                    String::new()
                },
                segments: vec![(value, HitTarget::StatusFusion, text_muted_style())],
            });
        }
    }
    rows
}

fn format_candidate(candidate: &TierCandidate) -> String {
    let model = format_model_and_effort(candidate.model_id.as_deref(), candidate.effort.as_deref());
    match model {
        Some(model) => format!("{}/{model}", candidate.harness_id),
        None => candidate.harness_id.clone(),
    }
}

fn format_model_and_effort(model: Option<&str>, effort: Option<&str>) -> Option<String> {
    let parts = [model.map(short_model_id), effort]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>();
    (!parts.is_empty()).then(|| parts.join("/"))
}

fn wrap_roster_entries(entries: &[String], width: usize, compact: bool) -> Vec<String> {
    let joined = entries.join(" · ");
    if compact || joined.width() <= width {
        return vec![truncate_width(&joined, width)];
    }
    let mut lines: Vec<String> = Vec::new();
    for entry in entries {
        if let Some(last) = lines.last_mut()
            && last.width() + 3 + entry.width() <= width
        {
            last.push_str(" · ");
            last.push_str(entry);
        } else {
            lines.push(truncate_width(entry, width));
        }
    }
    if lines.len() > MAX_CANDIDATE_LINES {
        lines.truncate(MAX_CANDIDATE_LINES);
        if let Some(last) = lines.last_mut() {
            *last = truncate_width(&format!("{last} …"), width);
        }
    }
    lines
}

fn roster_label_width(rows: &[CardRow]) -> usize {
    rows.iter()
        .filter_map(|row| match row {
            CardRow::Roster { label, .. } => Some(label.width()),
            _ => None,
        })
        .max()
        .unwrap_or(0)
        .saturating_add(2)
}

fn actions_fit_two_columns(inner_width: usize) -> bool {
    let command_w = QUICK_ACTIONS
        .iter()
        .map(|(cmd, _)| cmd.width())
        .max()
        .unwrap_or(8);
    let label_w = QUICK_ACTIONS
        .iter()
        .map(|(_, key)| t!(*key).width())
        .max()
        .unwrap_or(8);
    let cell_w = command_w + 2 + label_w;
    inner_width >= cell_w * 2 + 4
}

fn render_card_row(
    frame: &mut Frame<'_>,
    area: Rect,
    row: CardRow,
    state: &TuiState,
    layout: &CardLayout,
    hit_map: &mut HitMap,
) {
    let CardLayout {
        width,
        label_width,
        bordered,
        bg_style,
        ..
    } = *layout;
    let bg = bg_style.bg.unwrap_or_default();
    match row {
        CardRow::Header => render_header_row(frame, area, state, width, bg_style),
        CardRow::Rule => {
            let rule = if bordered && area.width >= 2 {
                format!(
                    "├{}┤",
                    "─".repeat(usize::from(area.width).saturating_sub(2))
                )
            } else {
                "─".repeat(usize::from(area.width))
            };
            let rule_bg = if bordered {
                crate::tui_app::theme::canvas_bg()
            } else {
                bg
            };
            frame.render_widget(
                Paragraph::new(Span::styled(
                    rule,
                    Style::default().fg(border_color()).bg(rule_bg),
                )),
                area,
            );
        }
        CardRow::NoHarness => {
            let cue = truncate_width(&t!(app::WELCOME_NO_HARNESS_CUE), width);
            let cue_w = cue.width() as u16;
            hit_map.push_target(
                Rect::new(area.x, area.y, cue_w, 1),
                HitTarget::StatusHarnesses,
            );
            frame.render_widget(
                Paragraph::new(Span::styled(
                    cue,
                    accent_style().bg(bg).add_modifier(Modifier::BOLD),
                )),
                area,
            );
        }
        CardRow::Roster { label, segments } => {
            let mut spans = Vec::new();
            let padded_label = format!("{label:<label_width$}");
            spans.push(Span::styled(padded_label, text_muted_style().bg(bg)));
            let mut column = area.x + label_width as u16;
            let mut remaining = width.saturating_sub(label_width);
            for (text, target, style) in segments {
                let shown = truncate_width(&text, remaining);
                let shown_w = shown.width();
                if shown_w == 0 {
                    break;
                }
                hit_map.push_target(Rect::new(column, area.y, shown_w as u16, 1), target);
                spans.push(Span::styled(shown, style.bg(bg)));
                column += shown_w as u16;
                remaining = remaining.saturating_sub(shown_w);
            }
            frame.render_widget(Paragraph::new(Line::from(spans)), area);
        }
        CardRow::Actions(indices) => {
            render_actions_row(frame, area, &indices, layout, hit_map);
        }
    }
}

fn render_header_row(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    width: usize,
    bg_style: Style,
) {
    let brand = "acpc";
    let version = format!(" v{}", env!("CARGO_PKG_VERSION"));
    let left_w = brand.width() + version.width();
    let folder = state
        .session
        .local_cwd
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| state.session.local_cwd.display().to_string());
    let workspace = match state.session.git_branch.as_deref() {
        Some(branch) if !branch.is_empty() => format!("{folder} · {branch}"),
        _ => folder,
    };
    let right_room = width.saturating_sub(left_w + 2);
    let shown_workspace = if right_room >= 8 {
        keep_end(&workspace, right_room)
    } else {
        String::new()
    };
    let gap = width.saturating_sub(left_w + shown_workspace.width());
    let mut spans = vec![
        Span::styled(
            brand,
            accent_style()
                .bg(bg_style.bg.unwrap_or_default())
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            version,
            Style::default()
                .fg(text_faint_color())
                .bg(bg_style.bg.unwrap_or_default()),
        ),
    ];
    if !shown_workspace.is_empty() {
        spans.push(Span::styled(" ".repeat(gap), bg_style));
        spans.push(Span::styled(
            shown_workspace,
            Style::default()
                .fg(text_color())
                .bg(bg_style.bg.unwrap_or_default()),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_actions_row(
    frame: &mut Frame<'_>,
    area: Rect,
    indices: &[usize],
    layout: &CardLayout,
    hit_map: &mut HitMap,
) {
    let CardLayout {
        width,
        two_columns,
        bg_style,
        ..
    } = *layout;
    let command_w = QUICK_ACTIONS
        .iter()
        .map(|(cmd, _)| cmd.width())
        .max()
        .unwrap_or(8);
    let col_w = if two_columns { width / 2 } else { width };
    let mut spans = Vec::new();
    let mut cursor = 0usize;
    for (slot, &action_index) in indices.iter().enumerate() {
        let Some(&(command, label_key)) = QUICK_ACTIONS.get(action_index) else {
            continue;
        };
        if slot > 0 {
            let target_col = col_w.max(cursor + 2);
            if target_col > cursor {
                spans.push(Span::styled(" ".repeat(target_col - cursor), bg_style));
                cursor = target_col;
            }
        }
        let room = width.saturating_sub(cursor);
        if room == 0 {
            break;
        }
        let label = t!(label_key).into_owned();
        let cmd_pad = command_w.saturating_sub(command.width()) + 2;
        let desc_room = if two_columns && slot == 0 {
            col_w.saturating_sub(command.width() + cmd_pad + 2)
        } else {
            room.saturating_sub(command.width() + cmd_pad)
        };
        let shown_label = truncate_width(&label, desc_room);
        let item_w = command.width()
            + if shown_label.is_empty() {
                0
            } else {
                cmd_pad + shown_label.width()
            };
        hit_map.push_target(
            Rect::new(area.x + cursor as u16, area.y, item_w.min(room) as u16, 1),
            HitTarget::WelcomeAction(command),
        );
        spans.push(Span::styled(
            command,
            accent_style()
                .bg(bg_style.bg.unwrap_or_default())
                .add_modifier(Modifier::BOLD),
        ));
        cursor += command.width();
        if !shown_label.is_empty() {
            spans.push(Span::styled(" ".repeat(cmd_pad), bg_style));
            spans.push(Span::styled(
                shown_label.clone(),
                text_muted_style().bg(bg_style.bg.unwrap_or_default()),
            ));
            cursor += cmd_pad + shown_label.width();
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}
