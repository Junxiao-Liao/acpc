use acpc_protocol::orchestration::{BoardPost, USER_ON_BOARD};
use crossterm::event::KeyCode;
use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

use super::board_state::SharedBoard;
use super::board_summary::{board_title, board_totals, member_name, recipient_label};
use super::board_view::{BoardField, BoardView};
use crate::clock_time::clock_time;
use crate::strings::{app, boards as strings};
use crate::tui_app::markdown::{render_markdown_wrapped, wrap_segments, wrap_text};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render::{render_hairline, truncate_width};
use crate::tui_app::research::lines::plain_lines;
use crate::tui_app::state::{RenderMetrics, TuiState};
use crate::tui_app::text_sanitize::{pad_display_width, sanitize_terminal_text};
use crate::tui_app::theme::{
    EMPTY_GUTTER, FOCUS_GUTTER, ThemeId, accent_style, active_theme, border_color, focus_modifier,
    row_focus_bg, text_color, text_faint_color, text_muted_style, text_strong_style, title_style,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, ScrollZone, render_screen_chrome, render_scrollbar,
};

const TALLEST_MESSAGE: usize = 4;
const MARGIN: &str = "  ";
const INDENT: &str = "    ";
const FIRST_COLUMN: u16 = 2;

#[derive(PartialEq, Eq)]
struct DrawnVersion {
    board: String,
    posts: usize,
    names: Vec<String>,
    width: usize,
    theme: ThemeId,
}

pub(crate) struct DrawnPosts {
    version: DrawnVersion,
    lines: Vec<Line<'static>>,
}

pub(crate) fn render_board_view(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    metrics: &mut RenderMetrics,
) {
    let Some(Overlay::Board(view)) = &state.overlay.overlay else {
        return;
    };
    let board = state.streaming.boards.get(&view.board);
    let title = board_title(&view.board);
    let takes_posts = board.is_some_and(|board| board.takes_posts);
    let body = render_screen_chrome(
        frame,
        area,
        &["acpc", &title],
        Vec::new(),
        &key_hints(view, takes_posts),
        &mut metrics.hit_map,
    );
    let Some(board) = board else {
        return;
    };
    let totals = board_totals(state, board);
    let totals = wrap_segments(
        totals.iter().map(String::as_str),
        usize::from(body.width).saturating_sub(2),
    );
    let message_height = board
        .draft
        .message
        .visual_height(body.width.into(), TALLEST_MESSAGE);
    let form_height = if takes_posts { 2 + message_height } else { 0 };
    let [totals_area, posts_area, form_area] = Layout::vertical([
        Constraint::Length(totals.len() as u16 + 1),
        Constraint::Fill(1),
        Constraint::Length(form_height),
    ])
    .areas(body);
    let totals = totals
        .into_iter()
        .map(|row| Line::styled(format!("{MARGIN}{row}"), text_muted_style()))
        .collect::<Vec<_>>();
    frame.render_widget(Paragraph::new(totals), totals_area);
    render_posts(frame, posts_area, state, (view, board), metrics);
    if takes_posts {
        render_form(frame, form_area, state, (view, board), &mut metrics.hit_map);
    }
}

fn key_hints(
    view: &BoardView,
    takes_posts: bool,
) -> Vec<(
    &'static str,
    std::borrow::Cow<'static, str>,
    Option<HitTarget>,
)> {
    let close = ("Esc", t!(app::HINT_BACK), Some(HitTarget::CloseOverlay));
    if !takes_posts {
        return vec![("↑↓", t!(app::HINT_SCROLL), None), close];
    }
    let first = match view.field {
        BoardField::To => ("←→", t!(app::HINT_CHANGE), None),
        BoardField::Message => {
            let press = HitTarget::PressKey(KeyCode::Enter);
            ("Enter", t!(strings::HINT_POST), Some(press))
        }
    };
    vec![
        first,
        ("↑↓", t!(strings::HINT_FIELD), None),
        ("PgUp PgDn", t!(app::HINT_SCROLL), None),
        close,
    ]
}

fn render_posts(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    (view, board): (&BoardView, &SharedBoard),
    metrics: &mut RenderMetrics,
) {
    metrics
        .hit_map
        .push_scroll_zone(area, ScrollZone::OverlayList);
    let width = usize::from(area.width).saturating_sub(2);
    let version = DrawnVersion {
        board: view.board.clone(),
        posts: board.posts.len(),
        names: board
            .workers
            .iter()
            .map(|worker| member_name(state, worker))
            .collect(),
        width,
        theme: active_theme(),
    };
    let known = metrics.drawn_posts.take();
    let known = known.filter(|known| known.version == version);
    let posts = metrics
        .drawn_posts
        .insert(known.unwrap_or_else(|| DrawnPosts {
            lines: posts_lines(state, board, width),
            version,
        }));
    let height = usize::from(area.height);
    let last_top = posts.lines.len().saturating_sub(height);
    let top = view.scrolled_to.map_or(last_top, |top| top.min(last_top));
    let shown = posts.lines.iter().skip(top).take(height).cloned();
    frame.render_widget(Paragraph::new(shown.collect::<Vec<_>>()), area);
    if let Some(scrollbar) = render_scrollbar(
        frame,
        area,
        posts.lines.len(),
        height,
        top,
        state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList),
    ) {
        metrics
            .hit_map
            .push_scrollbar(ScrollZone::OverlayList, scrollbar);
    }
}

fn posts_lines(state: &TuiState, board: &SharedBoard, width: usize) -> Vec<Line<'static>> {
    if board.posts.is_empty() {
        let text = format!("{MARGIN}{}", t!(strings::NO_POSTS));
        return vec![Line::styled(text, text_muted_style())];
    }
    let posts: Vec<_> = board
        .posts
        .values()
        .map(|post| post_lines(state, post, width))
        .collect();
    posts.join(&Line::default())
}

fn post_lines(state: &TuiState, post: &BoardPost, width: usize) -> Vec<Line<'static>> {
    let author_style = if post.from == USER_ON_BOARD {
        accent_style()
    } else {
        title_style()
    };
    let heading = Line::from(vec![
        Span::styled(
            format!("{MARGIN}{}  ", clock_time(post.posted_at_ms)),
            Style::default().fg(text_faint_color()),
        ),
        Span::styled(
            member_name(state, &post.from),
            author_style.add_modifier(Modifier::BOLD),
        ),
    ]);
    let text = render_markdown_wrapped(&sanitize_terminal_text(&post.text), width);
    with_recipients(state, heading, &post.to, width)
        .into_iter()
        .chain(plain_lines(text.lines))
        .collect()
}

fn with_recipients(
    state: &TuiState,
    mut heading: Line<'static>,
    to: &[String],
    width: usize,
) -> Vec<Line<'static>> {
    if to.is_empty() {
        return vec![heading];
    }
    let names: Vec<_> = to.iter().map(|member| member_name(state, member)).collect();
    let names = format!("→ {}", names.join(", "));
    if heading.width() + 1 + names.width() <= width {
        heading.push_span(Span::styled(format!(" {names}"), text_muted_style()));
        return vec![heading];
    }
    let rows = wrap_text(&names, width.saturating_sub(INDENT.len()));
    let rows = rows
        .into_iter()
        .map(|row| Line::styled(format!("{INDENT}{row}"), text_muted_style()));
    std::iter::once(heading).chain(rows).collect()
}

fn render_form(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    (view, board): (&BoardView, &SharedBoard),
    hit_map: &mut HitMap,
) {
    let [rule, to_area, message_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Fill(1),
    ])
    .areas(area);
    render_hairline(frame, rule, border_color());
    let to_has_focus = view.field == BoardField::To;
    frame.render_widget(to_line(state, board, to_has_focus, to_area.width), to_area);
    hit_map.push_target(to_area, HitTarget::BoardField(BoardField::To));
    let placeholder = t!(strings::MESSAGE_PLACEHOLDER);
    let mut message = board.draft.message.render(
        message_area.width.into(),
        message_area.height.into(),
        !to_has_focus,
        &placeholder,
    );
    if to_has_focus && let Some(first) = message.lines.first_mut() {
        if let Some(gutter) = first.spans.first_mut() {
            *gutter = Span::raw(EMPTY_GUTTER);
        }
    } else {
        frame.set_cursor_position((
            message_area.x + message.cursor_col,
            message_area.y + message.cursor_row,
        ));
    }
    frame.render_widget(Paragraph::new(message.lines), message_area);
    hit_map.push_target(message_area, HitTarget::BoardField(BoardField::Message));
}

fn to_line(state: &TuiState, board: &SharedBoard, focused: bool, width: u16) -> Line<'static> {
    let width = usize::from(width);
    let lead = format!("{} ", t!(strings::TO));
    let room = width.saturating_sub(lead.width() + usize::from(FIRST_COLUMN) * 3);
    let value = truncate_width(&recipient_label(state, board.draft.to.as_deref()), room);
    if !focused {
        return Line::from(vec![
            Span::raw(EMPTY_GUTTER),
            Span::styled(lead, text_muted_style()),
            Span::styled(value, Style::default().fg(text_color())),
        ]);
    }
    let text = pad_display_width(&format!("{lead}‹ {value} ›"), width.saturating_sub(2));
    Line::from(vec![
        Span::styled(FOCUS_GUTTER, accent_style()),
        Span::styled(text, text_strong_style()),
    ])
    .patch_style(
        Style::default()
            .bg(row_focus_bg())
            .add_modifier(Modifier::BOLD | focus_modifier()),
    )
}
