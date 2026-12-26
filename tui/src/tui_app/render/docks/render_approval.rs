use std::borrow::Cow;
use std::path::Path;
use std::sync::Arc;

use acpc_protocol::approvals::{PermissionCard, PermissionDecision};
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;
use uuid::Uuid;

use crate::approval_lines::{ApprovalLine, ApprovalLineKind, approval_lines};
use crate::strings::approvals;
use crate::tui_app::markdown::{wrap_name, wrap_words};
use crate::tui_app::render::render_hairline;
use crate::tui_app::text_sanitize::sanitize_single_line;
use crate::tui_app::theme::{
    ThemeId, accent_color, active_theme, err_color, filled_style, ok_color, text_color,
    text_muted_style, text_strong_style, warn_color, warn_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, preserve_inner_spaces, render_scrollbar,
};

const SIDE_MARGIN: usize = 1;
const CONTINUED_LINE_INDENT: usize = 4;
const SCOPE_ROWS_ABOVE_BUTTONS: usize = 2;
const CONTENT_ROWS_IN_VIEW: usize = 3;

pub(crate) struct ApprovalInteraction {
    pub selected: usize,
    pub has_focus: bool,
    pub scroll: usize,
    pub scrollbar_dragging: bool,
}

pub(crate) struct WrappedApproval {
    decision_id: Uuid,
    width: usize,
    theme: ThemeId,
    rows: Arc<[Line<'static>]>,
}

pub(crate) struct ApprovalCard {
    heading: Vec<Line<'static>>,
    content: Arc<[Line<'static>]>,
    always_scope: Vec<Line<'static>>,
    scope_follows_content: bool,
    buttons: Vec<Vec<Button>>,
}

struct Button {
    text: String,
    style: Style,
    choice: Option<usize>,
}

pub(crate) struct ApprovalSubject<'a> {
    pub card: &'a PermissionCard,
    pub origin: &'a str,
    pub waiting_cards: usize,
    pub session_cwd: &'a Path,
}

impl ApprovalCard {
    pub(crate) fn new(
        subject: &ApprovalSubject<'_>,
        interaction: &ApprovalInteraction,
        width: u16,
        last_wrapped: &mut Option<WrappedApproval>,
    ) -> Self {
        let text_width = usize::from(width).saturating_sub(2 * SIDE_MARGIN).max(8);
        Self {
            heading: heading_rows(subject, text_width),
            content: wrapped_content(subject, text_width, last_wrapped),
            always_scope: always_scope_rows(subject.card, text_width),
            scope_follows_content: false,
            buttons: button_rows(subject.card, interaction, text_width),
        }
    }

    pub(crate) fn within(mut self, available_rows: u16) -> Self {
        let scope_rows = self.always_scope.len();
        let needed_rows =
            self.rows_around_content() + scope_rows + self.content.len().min(CONTENT_ROWS_IN_VIEW);
        self.scope_follows_content =
            scope_rows > SCOPE_ROWS_ABOVE_BUTTONS || needed_rows > usize::from(available_rows);
        self
    }

    fn rows_around_content(&self) -> usize {
        1 + self.heading.len() + self.buttons.len()
    }

    pub(crate) fn height(&self) -> u16 {
        let rows = self.rows_around_content() + self.content.len() + self.always_scope.len();
        u16::try_from(rows).unwrap_or(u16::MAX)
    }

    pub(crate) fn render(
        self,
        frame: &mut Frame<'_>,
        area: Rect,
        interaction: &ApprovalInteraction,
        hit_map: &mut HitMap,
    ) {
        let (scrolled_scope, fixed_scope) = if self.scope_follows_content {
            (self.always_scope, Vec::new())
        } else {
            (Vec::new(), self.always_scope)
        };
        let rows = |lines: usize| Constraint::Length(lines as u16);
        let [rule, heading, content, always_scope, buttons] = Layout::vertical([
            Constraint::Length(1),
            rows(self.heading.len()),
            Constraint::Fill(1),
            rows(fixed_scope.len()),
            rows(self.buttons.len()),
        ])
        .areas(area);
        render_hairline(frame, rule, warn_color());
        frame.render_widget(Paragraph::new(self.heading), heading);
        hit_map.push_scroll_zone(area, ScrollZone::Approval);
        let content_rows = [&*self.content, &scrolled_scope];
        render_content(frame, content, content_rows, interaction, hit_map);
        frame.render_widget(Paragraph::new(fixed_scope), always_scope);
        render_buttons(frame, buttons, self.buttons, hit_map);
        preserve_inner_spaces(frame, area);
    }
}

fn with_margin(text: String, style: Style) -> Line<'static> {
    Line::from(vec![
        Span::raw(" ".repeat(SIDE_MARGIN)),
        Span::styled(text, style),
    ])
}

fn heading_rows(subject: &ApprovalSubject<'_>, width: usize) -> Vec<Line<'static>> {
    let origin = sanitize_single_line(subject.origin);
    let heading = t!(approvals::HEADING, origin = origin);
    let heading = if subject.waiting_cards > 1 {
        let position = t!(approvals::POSITION, count = subject.waiting_cards);
        format!("{heading} · {position}")
    } else {
        heading.into_owned()
    };
    wrap_name(&heading, width)
        .into_iter()
        .map(|row| with_margin(row, warn_style().add_modifier(Modifier::BOLD)))
        .collect()
}

fn always_scope_rows(card: &PermissionCard, width: usize) -> Vec<Line<'static>> {
    card.always_applies_to
        .iter()
        .filter(|_| card.can_always_this_session)
        .map(|scope| t!(approvals::ALWAYS_APPLIES_TO, scope = scope))
        .flat_map(|line| wrap_name(&line, width))
        .map(|row| with_margin(row, text_muted_style()))
        .collect()
}

fn wrapped_content(
    subject: &ApprovalSubject<'_>,
    width: usize,
    last_wrapped: &mut Option<WrappedApproval>,
) -> Arc<[Line<'static>]> {
    let decision_id = subject.card.decision_id;
    let theme = active_theme();
    let known = last_wrapped.take().filter(|last| {
        last.decision_id == decision_id && last.width == width && last.theme == theme
    });
    let wrapped = known.unwrap_or_else(|| WrappedApproval {
        decision_id,
        width,
        theme,
        rows: approval_lines(subject.card, subject.session_cwd)
            .iter()
            .flat_map(|line| content_rows(line, width))
            .collect(),
    });
    let rows = Arc::clone(&wrapped.rows);
    *last_wrapped = Some(wrapped);
    rows
}

fn content_rows(line: &ApprovalLine, width: usize) -> Vec<Line<'static>> {
    let style = match line.kind {
        ApprovalLineKind::Heading => text_strong_style(),
        ApprovalLineKind::Command | ApprovalLineKind::Place | ApprovalLineKind::Argument => {
            Style::default().fg(text_color())
        }
        ApprovalLineKind::Added => Style::default().fg(ok_color()),
        ApprovalLineKind::Removed => Style::default().fg(err_color()),
        ApprovalLineKind::Unchanged | ApprovalLineKind::Explanation => text_muted_style(),
        ApprovalLineKind::LeftOut => warn_style(),
    };
    wrap_words(&line.text, width.saturating_sub(CONTINUED_LINE_INDENT))
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let indent = if index == 0 { 0 } else { CONTINUED_LINE_INDENT };
            with_margin(format!("{}{}", " ".repeat(indent), row.text), style)
        })
        .collect()
}

fn render_content(
    frame: &mut Frame<'_>,
    area: Rect,
    rows: [&[Line<'static>]; 2],
    interaction: &ApprovalInteraction,
    hit_map: &mut HitMap,
) {
    let height = usize::from(area.height);
    let total_rows = rows.iter().map(|part| part.len()).sum::<usize>();
    let rows = |first: usize, count: usize| {
        let shown = rows.into_iter().flatten().skip(first).take(count);
        Paragraph::new(shown.cloned().collect::<Vec<_>>())
    };
    if total_rows <= height {
        frame.render_widget(rows(0, height), area);
        return;
    }
    let shown_rows = height.saturating_sub(1).max(1);
    let last_scroll = total_rows - shown_rows;
    let scroll = interaction.scroll.min(last_scroll);
    let below = last_scroll - scroll;
    let hidden_rows = if below > 0 {
        t!(approvals::LINES_BELOW, count = below)
    } else {
        t!(approvals::LINES_ABOVE, count = scroll)
    };
    let [text_area, hidden_area] =
        Layout::vertical([Constraint::Fill(1), rows_after_first(area.height)]).areas(area);
    frame.render_widget(rows(scroll, shown_rows), text_area);
    frame.render_widget(
        Paragraph::new(with_margin(hidden_rows.into_owned(), warn_style())),
        hidden_area,
    );
    if let Some(scrollbar) = render_scrollbar(
        frame,
        text_area,
        total_rows,
        shown_rows,
        scroll,
        interaction.scrollbar_dragging,
    ) {
        hit_map.push_scrollbar(ScrollZone::Approval, scrollbar);
    }
}

fn rows_after_first(height: u16) -> Constraint {
    Constraint::Length(u16::from(height > 1))
}

fn button_rows(
    card: &PermissionCard,
    interaction: &ApprovalInteraction,
    width: usize,
) -> Vec<Vec<Button>> {
    let choices = approval_choices(card);
    let selected = interaction.selected.min(choices.len().saturating_sub(1));
    let answers = choices.into_iter().enumerate().map(|(index, decision)| {
        let style = if interaction.has_focus && index == selected {
            filled_style(accent_color())
        } else {
            text_muted_style()
        };
        Button {
            text: format!(" {} ", choice_label(card, decision, interaction.has_focus)),
            style,
            choice: Some(index),
        }
    });
    let way_back = (!interaction.has_focus).then(|| Button {
        text: format!(" {} ", t!(approvals::RETURN_TO_CARD)),
        style: text_strong_style(),
        choice: None,
    });
    answers
        .chain(way_back)
        .fold(Vec::new(), |mut rows, button| {
            let fits = rows.last().is_some_and(|row: &Vec<Button>| {
                let used = row
                    .iter()
                    .map(|button| button.text.width() + 1)
                    .sum::<usize>();
                used + button.text.width() <= width
            });
            match rows.last_mut() {
                Some(row) if fits => row.push(button),
                _ => rows.push(vec![button]),
            }
            rows
        })
}

fn render_buttons(frame: &mut Frame<'_>, area: Rect, rows: Vec<Vec<Button>>, hit_map: &mut HitMap) {
    for (row, y) in rows.into_iter().zip(area.top()..area.bottom()) {
        let mut x = area.x + SIDE_MARGIN as u16;
        for button in row {
            let button_area = Rect::new(x, y, button.text.width() as u16, 1).intersection(area);
            if let Some(choice) = button.choice {
                hit_map.push_target(button_area, HitTarget::ApprovalChoice(choice));
            }
            x += button.text.width() as u16 + 1;
            frame.render_widget(Span::styled(button.text, button.style), button_area);
        }
    }
}

pub(crate) fn approval_choices(card: &PermissionCard) -> Vec<PermissionDecision> {
    [
        (card.can_approve, PermissionDecision::Approve),
        (
            card.can_always_this_session,
            PermissionDecision::AlwaysThisSession,
        ),
        (card.can_deny, PermissionDecision::Deny),
        (true, PermissionDecision::Cancel),
    ]
    .into_iter()
    .filter_map(|(available, decision)| available.then_some(decision))
    .collect()
}

fn choice_label(
    card: &PermissionCard,
    decision: PermissionDecision,
    has_focus: bool,
) -> Cow<'static, str> {
    match decision {
        PermissionDecision::Approve => t!(approvals::ALLOW_ONCE),
        PermissionDecision::AlwaysThisSession if card.web_for_research => {
            t!(approvals::WEB_FOR_RESEARCH)
        }
        PermissionDecision::AlwaysThisSession => t!(approvals::ALWAYS),
        PermissionDecision::Deny => t!(approvals::DENY),
        PermissionDecision::Cancel if has_focus => t!(approvals::CANCEL_WITH_KEY),
        PermissionDecision::Cancel => t!(approvals::CANCEL),
    }
}
