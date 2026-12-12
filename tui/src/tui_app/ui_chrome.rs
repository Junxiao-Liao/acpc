use ratatui::Frame;
use ratatui::buffer::Buffer;
use ratatui::layout::Rect;
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, BorderType, Borders, Clear, Paragraph};
use unicode_width::UnicodeWidthStr;

use crate::tui_app::theme::{
    ACCENT, BORDER, BORDER_FOCUS, CRUMB_SEP, DIVIDER_ACTIVE, DIVIDER_IDLE, EMPTY_GUTTER,
    FOCUS_GUTTER, HAIRLINE, HOVER_BG, ROW_FOCUS_BG, SCROLL_THUMB, SCROLL_THUMB_COLOR, SCROLL_TRACK,
    SCROLL_TRACK_COLOR, SURFACE_RAISED, TEXT_FAINT, TEXT_MUTED, TEXT_STRONG,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HitTarget {
    Composer,
    SlashItem(usize),
    ApprovalChoice(usize),
    StatusFusion,
    StatusHarnesses,
    StatusModel,
    StatusWorkers,
    StatusCopyMode,
    StatusHelp,
    StatusScrollBottom,
    WelcomeAction(&'static str),
    CopyCodeBlock(usize),
    ToastDismiss,
    SetupStep(usize),
    SetupStartSession,
    SetupAddCustom,
    SetupSyncRegistry,
    SetupFilterInput,
    SetupConfiguredRow(usize),
    SetupRegistryRow(usize),
    SetupConsentConfirm,
    SetupConsentCancel,
    FormField(usize),
    FormToggleAdvanced,
    FormProbeButton,
    FormSaveButton,
    FormCancelButton,
    TierCard(usize),
    FusionRow(usize),
    FusionAction(&'static str),
    ModelSetupRow(usize),
    ModelSetupProbe(usize),
    PickerSearchInput,
    PickerRow(usize),
    PickerAction(&'static str),
    BridgeField(usize),
    BridgeSubmit,
    ResearchDepth,
    ResearchTopic,
    ActionHint(&'static str),
    CloseOverlay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScrollZone {
    Transcript,
    Workers,
    SetupLeft,
    SetupRight,
    OverlayList,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DividerId {
    MainWorkers,
    SetupSplit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ScrollbarMetrics {
    pub track_rect: Rect,
    pub thumb_top: u16,
    pub thumb_height: u16,
    pub max_offset: usize,
    pub viewport_items: usize,
    pub offset: usize,
}

impl ScrollbarMetrics {
    pub fn contains(&self, col: u16, row: u16) -> bool {
        col >= self.track_rect.x
            && col < self.track_rect.x.saturating_add(self.track_rect.width)
            && row >= self.track_rect.y
            && row < self.track_rect.y.saturating_add(self.track_rect.height)
    }

    pub fn is_on_thumb(&self, row: u16) -> bool {
        row >= self.thumb_top && row < self.thumb_top.saturating_add(self.thumb_height)
    }

    pub fn offset_for_row(&self, row: u16, grab_offset: u16) -> usize {
        let travel = self.track_rect.height.saturating_sub(self.thumb_height);
        if travel == 0 {
            return 0;
        }
        let desired = row
            .saturating_sub(self.track_rect.y)
            .saturating_sub(grab_offset)
            .min(travel);
        ((desired as u128 * self.max_offset as u128) / travel as u128) as usize
    }

    pub fn page_offset_for_track_click(&self, row: u16) -> usize {
        let next = if row < self.thumb_top {
            self.offset.saturating_sub(self.viewport_items.max(1))
        } else {
            self.offset.saturating_add(self.viewport_items.max(1))
        };
        next.min(self.max_offset)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DividerMetrics {
    pub id: DividerId,
    pub rect: Rect,
    pub container: Rect,
}

#[derive(Clone, Debug, Default)]
pub struct HitMap {
    targets: Vec<(Rect, HitTarget)>,
    scroll_zones: Vec<(Rect, ScrollZone)>,
    scrollbars: Vec<(ScrollZone, ScrollbarMetrics)>,
    dividers: Vec<DividerMetrics>,
}

impl HitMap {
    pub fn push_target(&mut self, rect: Rect, target: HitTarget) {
        if rect.width > 0 && rect.height > 0 {
            self.targets.push((rect, target));
        }
    }

    pub fn push_scroll_zone(&mut self, rect: Rect, zone: ScrollZone) {
        if rect.width > 0 && rect.height > 0 {
            self.scroll_zones.push((rect, zone));
        }
    }

    pub fn push_scrollbar(&mut self, zone: ScrollZone, metrics: ScrollbarMetrics) {
        if metrics.track_rect.width > 0 && metrics.track_rect.height > 0 {
            self.scrollbars.push((zone, metrics));
        }
    }

    pub fn push_divider(&mut self, metrics: DividerMetrics) {
        if metrics.rect.width > 0 && metrics.rect.height > 0 {
            self.dividers.push(metrics);
        }
    }

    pub fn hit_test(&self, col: u16, row: u16) -> Option<&HitTarget> {
        self.targets
            .iter()
            .rev()
            .find(|(rect, _)| rect_contains(*rect, col, row))
            .map(|(_, target)| target)
    }

    pub fn rect_for_target(&self, target: &HitTarget) -> Option<Rect> {
        self.targets
            .iter()
            .rev()
            .find(|(_, candidate)| candidate == target)
            .map(|(rect, _)| *rect)
    }

    pub fn scroll_zone_at(&self, col: u16, row: u16) -> Option<ScrollZone> {
        self.scroll_zones
            .iter()
            .rev()
            .find(|(rect, _)| rect_contains(*rect, col, row))
            .map(|(_, zone)| *zone)
    }

    pub fn scrollbar_at(&self, col: u16, row: u16) -> Option<(ScrollZone, ScrollbarMetrics)> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(_, metrics)| metrics.contains(col, row))
            .copied()
    }

    pub fn scrollbar_for_zone(&self, zone: ScrollZone) -> Option<ScrollbarMetrics> {
        self.scrollbars
            .iter()
            .rev()
            .find(|(candidate, _)| *candidate == zone)
            .map(|(_, metrics)| *metrics)
    }

    pub fn divider_at(&self, col: u16, row: u16) -> Option<DividerMetrics> {
        self.dividers
            .iter()
            .rev()
            .find(|item| rect_contains(item.rect, col, row))
            .copied()
    }

    pub fn divider_by_id(&self, id: DividerId) -> Option<DividerMetrics> {
        self.dividers
            .iter()
            .rev()
            .find(|item| item.id == id)
            .copied()
    }
}

pub fn rect_contains(rect: Rect, col: u16, row: u16) -> bool {
    col >= rect.x
        && col < rect.x.saturating_add(rect.width)
        && row >= rect.y
        && row < rect.y.saturating_add(rect.height)
}

pub fn render_scrollbar(
    frame: &mut Frame<'_>,
    area: Rect,
    total_items: usize,
    viewport_items: usize,
    offset: usize,
    dragging: bool,
) -> Option<ScrollbarMetrics> {
    if total_items <= viewport_items || area.width == 0 || area.height == 0 {
        return None;
    }
    let x = area.x + area.width - 1;
    let track_rect = Rect::new(x, area.y, 1, area.height);
    let max_offset = total_items.saturating_sub(viewport_items);
    let track_h = area.height as usize;
    let proportional =
        ((track_h as u128 * viewport_items as u128) / total_items.max(1) as u128) as usize;
    let thumb_height = proportional.clamp(1, track_h) as u16;
    let travel = area.height.saturating_sub(thumb_height);
    let clamped = offset.min(max_offset);
    let thumb_offset = ((travel as u128 * clamped as u128) / max_offset.max(1) as u128) as u16;
    let thumb_top = area.y + thumb_offset;
    let thumb_color = if dragging { ACCENT } else { SCROLL_THUMB_COLOR };
    let buf = frame.buffer_mut();
    for row in 0..area.height {
        buf.set_string(
            x,
            area.y + row,
            SCROLL_TRACK,
            Style::default().fg(SCROLL_TRACK_COLOR),
        );
    }
    for row in 0..thumb_height {
        buf.set_string(
            x,
            thumb_top + row,
            SCROLL_THUMB,
            Style::default().fg(thumb_color),
        );
    }
    Some(ScrollbarMetrics {
        track_rect,
        thumb_top,
        thumb_height,
        max_offset,
        viewport_items,
        offset: clamped,
    })
}

pub fn render_divider(frame: &mut Frame<'_>, rect: Rect, active: bool) {
    let glyph = if active { DIVIDER_ACTIVE } else { DIVIDER_IDLE };
    let color = if active { ACCENT } else { BORDER };
    let buf = frame.buffer_mut();
    for row in 0..rect.height {
        buf.set_string(rect.x, rect.y + row, glyph, Style::default().fg(color));
    }
}

pub fn panel_block(title: &str, focused: bool) -> Block<'static> {
    let border_type = if focused {
        BorderType::Thick
    } else {
        BorderType::Rounded
    };
    let border_color = if focused { BORDER_FOCUS } else { BORDER };
    let title_style = if focused {
        Style::default()
            .fg(TEXT_STRONG)
            .add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(TEXT_MUTED)
    };
    let mut block = Block::default()
        .borders(Borders::ALL)
        .border_type(border_type)
        .border_style(Style::default().fg(border_color))
        .title(Span::styled(format!(" {title} "), title_style));
    if focused {
        block = block.title_top(
            Line::from(Span::styled(
                " ● active ",
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
            ))
            .right_aligned(),
        );
    }
    block
}

pub fn render_screen_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    breadcrumbs: &[&str],
    right_spans: Vec<Span<'static>>,
    action_hints: &[(&str, &str, HitTarget)],
    hit_map: &mut HitMap,
) -> Rect {
    frame.render_widget(Clear, area);
    if area.height < 4 || area.width < 12 {
        return area;
    }

    let mut left_spans = vec![Span::raw(" ")];
    for (idx, crumb) in breadcrumbs.iter().enumerate() {
        if idx > 0 {
            left_spans.push(Span::styled(CRUMB_SEP, Style::default().fg(TEXT_FAINT)));
        }
        let is_last = idx + 1 == breadcrumbs.len();
        left_spans.push(Span::styled(
            (*crumb).to_owned(),
            if is_last {
                Style::default()
                    .fg(TEXT_STRONG)
                    .add_modifier(Modifier::BOLD)
            } else if idx == 0 {
                Style::default().fg(ACCENT).add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TEXT_MUTED)
            },
        ));
    }
    let title_line = compose_lr_line(left_spans, right_spans, area.width as usize);
    frame.render_widget(
        Paragraph::new(title_line),
        Rect::new(area.x, area.y, area.width, 1),
    );

    let rule = HAIRLINE.repeat(area.width as usize);
    frame.render_widget(
        Paragraph::new(Span::styled(rule.clone(), Style::default().fg(BORDER))),
        Rect::new(area.x, area.y + 1, area.width, 1),
    );
    let bottom_y = area.y + area.height - 1;
    frame.render_widget(
        Paragraph::new(Span::styled(rule, Style::default().fg(BORDER))),
        Rect::new(area.x, bottom_y - 1, area.width, 1),
    );
    render_action_bar(
        frame,
        Rect::new(area.x, bottom_y, area.width, 1),
        action_hints,
        hit_map,
    );

    Rect::new(
        area.x,
        area.y + 2,
        area.width,
        area.height.saturating_sub(4),
    )
}

pub fn render_dock_chrome(
    frame: &mut Frame<'_>,
    area: Rect,
    desired_height: u16,
    title: &str,
    right_hint: &str,
    hit_map: &mut HitMap,
) -> Rect {
    let max_h = ((area.height as u32 * 58) / 100).max(8) as u16;
    let height = desired_height.clamp(6, max_h).min(area.height);
    let dock = Rect::new(
        area.x,
        area.y.saturating_add(area.height.saturating_sub(height)),
        area.width,
        height,
    );
    frame.render_widget(Clear, dock);
    let mut block = Block::default()
        .borders(Borders::TOP | Borders::LEFT | Borders::RIGHT | Borders::BOTTOM)
        .border_type(BorderType::Thick)
        .border_style(Style::default().fg(BORDER_FOCUS))
        .style(Style::default().bg(SURFACE_RAISED))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(TEXT_STRONG)
                .add_modifier(Modifier::BOLD),
        ));
    if !right_hint.is_empty() {
        block = block.title_top(
            Line::from(Span::styled(
                format!(" {right_hint} "),
                Style::default().fg(TEXT_MUTED),
            ))
            .right_aligned(),
        );
    }
    let inner = block.inner(dock);
    frame.render_widget(block, dock);
    if !right_hint.is_empty() {
        let close_w = (right_hint.width() as u16 + 2).min(dock.width);
        hit_map.push_target(
            Rect::new(
                dock.x + dock.width.saturating_sub(close_w),
                dock.y,
                close_w,
                1,
            ),
            HitTarget::CloseOverlay,
        );
    }
    inner
}

pub fn render_action_bar(
    frame: &mut Frame<'_>,
    area: Rect,
    hints: &[(&str, &str, HitTarget)],
    hit_map: &mut HitMap,
) {
    let mut spans = vec![Span::raw(" ")];
    let mut col = area.x + 1;
    let limit = area.x + area.width;
    for (idx, (key, label, target)) in hints.iter().enumerate() {
        let sep_w = if idx > 0 { 3u16 } else { 0 };
        let item_w = (key.width() + 1 + label.width()) as u16;
        if col + sep_w + item_w > limit {
            break;
        }
        if idx > 0 {
            spans.push(Span::styled(" · ", Style::default().fg(TEXT_FAINT)));
            col += sep_w;
        }
        let start_col = col;
        spans.push(Span::styled(
            (*key).to_owned(),
            Style::default().fg(ACCENT).add_modifier(Modifier::BOLD),
        ));
        spans.push(Span::styled(
            format!(" {label}"),
            Style::default().fg(TEXT_MUTED),
        ));
        hit_map.push_target(Rect::new(start_col, area.y, item_w, 1), target.clone());
        col += item_w;
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

pub fn full_row(
    selected: bool,
    width: usize,
    left: &str,
    right: &str,
    left_color: Color,
    right_color: Color,
) -> Line<'static> {
    let (bg, gutter) = if selected {
        (ROW_FOCUS_BG, FOCUS_GUTTER)
    } else {
        (Color::Reset, EMPTY_GUTTER)
    };
    let mut left_style = Style::default()
        .fg(if selected { TEXT_STRONG } else { left_color })
        .bg(bg);
    if selected {
        left_style = left_style.add_modifier(Modifier::BOLD);
    }
    let gutter_style = Style::default()
        .fg(ACCENT)
        .bg(bg)
        .add_modifier(Modifier::BOLD);
    let right_style = Style::default().fg(right_color).bg(bg);
    let left_w = left.width();
    let right_w = right.width();
    let content_w = 2 + left_w + if right.is_empty() { 0 } else { 2 + right_w };
    let mut spans = vec![
        Span::styled(gutter, gutter_style),
        Span::styled(left.to_owned(), left_style),
    ];
    if !right.is_empty() {
        spans.push(Span::styled("  ", Style::default().bg(bg)));
        spans.push(Span::styled(right.to_owned(), right_style));
    }
    if content_w < width {
        spans.push(Span::styled(
            " ".repeat(width - content_w),
            Style::default().bg(bg),
        ));
    }
    Line::from(spans)
}

pub fn button_span(label: &str, focused: bool, accent: Color) -> Span<'static> {
    if focused {
        Span::styled(
            format!(" {label} "),
            Style::default()
                .fg(Color::Black)
                .bg(accent)
                .add_modifier(Modifier::BOLD),
        )
    } else {
        Span::styled(
            format!(" [{label}] "),
            Style::default().fg(accent).add_modifier(Modifier::BOLD),
        )
    }
}

pub fn compose_lr_line(
    mut left: Vec<Span<'static>>,
    right: Vec<Span<'static>>,
    width: usize,
) -> Line<'static> {
    let left_w: usize = left.iter().map(|s| s.content.as_ref().width()).sum();
    let right_w: usize = right.iter().map(|s| s.content.as_ref().width()).sum();
    let limit = width.saturating_sub(1);
    if right_w > 0 && left_w + 2 + right_w <= limit {
        left.push(Span::raw(" ".repeat(limit - left_w - right_w)));
        left.extend(right);
    }
    Line::from(left)
}

pub fn apply_hover_highlight(buffer: &mut Buffer, hit_map: &HitMap, target: Option<&HitTarget>) {
    let Some(target) = target else {
        return;
    };
    let Some(rect) = hit_map.rect_for_target(target) else {
        return;
    };
    let area = buffer.area;
    if area.width == 0 || area.height == 0 {
        return;
    }
    let max_row = area.y + area.height - 1;
    let max_col = area.x + area.width - 1;
    let r_from = rect.y.clamp(area.y, max_row);
    let r_to = rect
        .y
        .saturating_add(rect.height)
        .saturating_sub(1)
        .clamp(area.y, max_row);
    let c_from = rect.x.clamp(area.x, max_col);
    let c_to = rect
        .x
        .saturating_add(rect.width)
        .saturating_sub(1)
        .clamp(area.x, max_col);
    for row in r_from..=r_to {
        for col in c_from..=c_to {
            if let Some(cell) = buffer.cell_mut((col, row)) {
                if cell.bg == Color::Reset {
                    cell.set_bg(HOVER_BG);
                }
                cell.modifier.insert(Modifier::UNDERLINED);
            }
        }
    }
}

pub fn styled_field_row(
    focused: bool,
    width: usize,
    label: &str,
    label_width: usize,
    value_spans: Vec<Span<'static>>,
    hint: &str,
) -> Line<'static> {
    let bg = if focused { ROW_FOCUS_BG } else { Color::Reset };
    let gutter = if focused { FOCUS_GUTTER } else { EMPTY_GUTTER };
    let mut label_style = Style::default()
        .fg(if focused { TEXT_STRONG } else { TEXT_MUTED })
        .bg(bg);
    if focused {
        label_style = label_style.add_modifier(Modifier::BOLD);
    }
    let mut spans = vec![
        Span::styled(
            gutter,
            Style::default()
                .fg(ACCENT)
                .bg(bg)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!("{label:<label_width$}"), label_style),
    ];
    spans.extend(value_spans);
    if !hint.is_empty() {
        spans.push(Span::styled(
            format!("  {hint}"),
            Style::default().fg(TEXT_FAINT).bg(bg),
        ));
    }
    let used: usize = spans.iter().map(|s| s.content.as_ref().width()).sum();
    if used < width {
        spans.push(Span::styled(
            " ".repeat(width - used),
            Style::default().bg(bg),
        ));
    }
    Line::from(spans)
}
