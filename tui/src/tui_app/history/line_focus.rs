use crossterm::event::KeyCode;
use ratatui::style::{Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui_app::selection::RenderedLine;
use crate::tui_app::state::FocusedTranscriptItem;
use crate::tui_app::theme::{FOCUS_GUTTER, accent_style, focus_modifier, row_focus_bg};

#[derive(Clone, Copy)]
pub(crate) struct ShownLines<'a> {
    pub lines: &'a [RenderedLine],
    pub top: usize,
    pub height: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum FocusStep {
    Up,
    Down,
    Page(isize),
    First,
    Last,
}

impl FocusStep {
    pub(crate) fn of_key(code: KeyCode) -> Option<Self> {
        match code {
            KeyCode::Up => Some(Self::Up),
            KeyCode::Down => Some(Self::Down),
            KeyCode::PageUp => Some(Self::Page(-1)),
            KeyCode::PageDown => Some(Self::Page(1)),
            KeyCode::Home => Some(Self::First),
            KeyCode::End => Some(Self::Last),
            _ => None,
        }
    }
}

pub(crate) struct FocusMove {
    pub focused: Option<FocusedTranscriptItem>,
    pub top: usize,
}

pub(crate) fn target_of(line: &RenderedLine) -> Option<FocusedTranscriptItem> {
    if line.is_streaming_thought {
        return Some(FocusedTranscriptItem::StreamingThought);
    }
    line.fold_key
        .map(FocusedTranscriptItem::Fold)
        .or_else(|| {
            line.tool_card_key
                .clone()
                .map(FocusedTranscriptItem::ToolCard)
        })
        .or_else(|| {
            line.worker_session
                .clone()
                .map(FocusedTranscriptItem::Worker)
        })
        .or_else(|| line.board.clone().map(FocusedTranscriptItem::Board))
        .or_else(|| line.research.map(FocusedTranscriptItem::Research))
}

impl<'a> ShownLines<'a> {
    pub(crate) fn new(lines: &'a [RenderedLine], top: usize, height: usize) -> Self {
        Self {
            lines,
            top: top.min(lines.len().saturating_sub(height)),
            height,
        }
    }

    fn stops(&self) -> Vec<(usize, FocusedTranscriptItem)> {
        let mut stops: Vec<(usize, FocusedTranscriptItem)> = self
            .lines
            .iter()
            .enumerate()
            .filter_map(|(row, line)| Some((row, target_of(line)?)))
            .collect();
        stops.dedup_by(|right, left| right.1 == left.1);
        stops
    }

    fn last_top(&self) -> usize {
        self.lines.len().saturating_sub(self.height)
    }

    fn is_shown(&self, top: usize, row: usize) -> bool {
        (top..top + self.height).contains(&row)
    }

    pub(crate) fn top_with(&self, item: &FocusedTranscriptItem) -> usize {
        let row = self
            .lines
            .iter()
            .position(|line| target_of(line).as_ref() == Some(item));
        row.map_or(self.top, |row| self.top.min(row))
    }

    pub(crate) fn last_shown_item(&self) -> Option<FocusMove> {
        let stops = self.stops();
        let shown = stops.iter().rfind(|(row, _)| self.is_shown(self.top, *row));
        let (row, item) = shown.or_else(|| stops.last())?;
        Some(FocusMove {
            focused: Some(item.clone()),
            top: self.top_showing(*row),
        })
    }

    fn top_showing(&self, row: usize) -> usize {
        if self.is_shown(self.top, row) {
            self.top
        } else {
            row.saturating_sub(self.height / 2).min(self.last_top())
        }
    }

    pub(crate) fn after_step(
        &self,
        focused: Option<&FocusedTranscriptItem>,
        step: FocusStep,
    ) -> Option<FocusMove> {
        let stops = self.stops();
        let row = focused.and_then(|focused| {
            let stop = stops.iter().find(|(_, item)| item == focused);
            stop.map(|(row, _)| *row)
        });
        let moved = |top: usize, item: Option<&(usize, FocusedTranscriptItem)>| FocusMove {
            focused: item
                .map(|(_, item)| item.clone())
                .or_else(|| focused.cloned()),
            top,
        };
        match step {
            FocusStep::Up => {
                let previous = stops
                    .iter()
                    .rfind(|(stop, _)| *stop < row.unwrap_or(self.top + self.height));
                let top = match previous {
                    Some((stop, _)) if self.is_shown(self.top, *stop) => self.top,
                    _ => self.top.saturating_sub(1),
                };
                Some(moved(
                    top,
                    previous.filter(|(stop, _)| self.is_shown(top, *stop)),
                ))
            }
            FocusStep::Down => {
                let next = stops
                    .iter()
                    .find(|(stop, _)| row.map_or(*stop >= self.top, |row| *stop > row));
                let next_top = (self.top + 1).min(self.last_top());
                let top = match next {
                    Some((stop, _)) if self.is_shown(self.top, *stop) => self.top,
                    None if next_top == self.top => return None,
                    _ => next_top,
                };
                Some(moved(
                    top,
                    next.filter(|(stop, _)| self.is_shown(top, *stop)),
                ))
            }
            FocusStep::Page(pages) => {
                let page = self.height.saturating_sub(1).max(1).cast_signed();
                let top = self
                    .top
                    .saturating_add_signed(pages * page)
                    .min(self.last_top());
                let mut shown = stops.iter().filter(|(stop, _)| self.is_shown(top, *stop));
                let nearest = if pages < 0 {
                    shown.next()
                } else {
                    shown.next_back()
                };
                Some(moved(top, nearest))
            }
            FocusStep::First => Some(moved(
                0,
                stops.first().filter(|(stop, _)| self.is_shown(0, *stop)),
            )),
            FocusStep::Last => {
                let top = self.last_top();
                Some(moved(
                    top,
                    stops.last().filter(|(stop, _)| self.is_shown(top, *stop)),
                ))
            }
        }
    }
}

pub(crate) fn mark_focused(
    lines: Vec<Line<'static>>,
    rendered: &[RenderedLine],
    focused: Option<&FocusedTranscriptItem>,
) -> Vec<Line<'static>> {
    let Some(focused) = focused else {
        return lines;
    };
    let of_item = |line: &RenderedLine| target_of(line).as_ref() == Some(focused);
    let Some(start) = rendered.iter().position(of_item) else {
        return lines;
    };
    let header = rendered.iter().skip(start).take_while(|line| of_item(line));
    let header = start..start + header.count();
    let style = Style::default()
        .bg(row_focus_bg())
        .add_modifier(Modifier::BOLD | focus_modifier());
    lines
        .into_iter()
        .enumerate()
        .map(|(row, line)| {
            let line = if row == start {
                with_gutter(line)
            } else {
                line
            };
            if header.contains(&row) {
                with_accent(line).patch_style(style)
            } else {
                line
            }
        })
        .collect()
}

fn with_accent(mut line: Line<'static>) -> Line<'static> {
    if let Some(heading) = line.spans.get_mut(1) {
        heading.style = heading.style.patch(accent_style());
    }
    line
}

fn with_gutter(mut line: Line<'static>) -> Line<'static> {
    if let Some(first) = line.spans.first_mut()
        && let Some(rest) = first.content.strip_prefix("  ")
    {
        *first = Span::styled(format!("{FOCUS_GUTTER}{rest}"), first.style);
    }
    line
}
