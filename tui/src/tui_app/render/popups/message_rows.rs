use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::Line;
use ratatui::widgets::{Clear, Paragraph};
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::markdown::wrap_words;
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::state::{TuiState, on_one_line};
use crate::tui_app::theme::{surface_bg, warn_color};
use crate::tui_app::ui_chrome::{HitMap, HitTarget, toast_color};

pub(crate) struct MessageRows<'a> {
    pub text: &'a str,
    pub color: Color,
    pub on_click: HitTarget,
}

impl MessageRows<'_> {
    pub(crate) fn render_at_top(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        hit_map: &mut HitMap,
    ) -> u16 {
        let rows = self.rows(area);
        let height = rows.len() as u16;
        self.render(frame, Rect { height, ..area }, rows, hit_map);
        height
    }

    pub(crate) fn render_at_bottom(&self, frame: &mut Frame<'_>, area: Rect, hit_map: &mut HitMap) {
        let rows = self.rows(area);
        let height = rows.len() as u16;
        let y = area.bottom() - height;
        self.render(frame, Rect { y, height, ..area }, rows, hit_map);
    }

    fn rows(&self, area: Rect) -> Vec<Line<'static>> {
        wrap_words(self.text, usize::from(area.width).saturating_sub(2))
            .into_iter()
            .take(area.height.into())
            .map(|row| Line::raw(format!(" {}", row.text)))
            .collect()
    }

    fn render(
        &self,
        frame: &mut Frame<'_>,
        area: Rect,
        rows: Vec<Line<'static>>,
        hit_map: &mut HitMap,
    ) {
        hit_map.mask_rect(area);
        hit_map.push_target(area, self.on_click.clone());
        frame.render_widget(Clear, area);
        frame.render_widget(
            Paragraph::new(rows).style(Style::default().fg(self.color).bg(surface_bg())),
            area,
        );
    }
}

pub(crate) fn render_messages_over_a_screen(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    overlay: &Overlay,
    hit_map: &mut HitMap,
) {
    if matches!(overlay, Overlay::Form(_)) {
        return;
    }
    let mut below_title = Rect {
        y: area.y + 1,
        height: area.height - 1,
        ..area
    };
    let toast = state
        .notifications
        .toast
        .as_ref()
        .filter(|toast| !screen_shows(overlay, &toast.message))
        .map(|toast| MessageRows {
            text: &toast.message,
            color: toast_color(toast.kind),
            on_click: HitTarget::ToastDismiss,
        });
    let waiting = waiting_message(state);
    let waiting = waiting.as_deref().map(|text| MessageRows {
        text,
        color: warn_color(),
        on_click: HitTarget::CloseOverlay,
    });
    for message in toast.into_iter().chain(waiting) {
        let height = message.render_at_top(frame, below_title, hit_map);
        below_title = Rect {
            y: below_title.y + height,
            height: below_title.height - height,
            ..below_title
        };
    }
}

fn waiting_message(state: &TuiState) -> Option<std::borrow::Cow<'static, str>> {
    let approvals = !state.overlay.approvals.cards.is_empty();
    let questions = !state.overlay.pending_forms.is_empty();
    match (approvals, questions) {
        (true, _) => Some(t!(app::APPROVAL_WAITS)),
        (false, true) => Some(t!(app::QUESTION_WAITS)),
        (false, false) => None,
    }
}

fn screen_shows(overlay: &Overlay, message: &str) -> bool {
    let status = match overlay {
        Overlay::Connect(screen) => &screen.status,
        Overlay::Tiers(screen) => &screen.status,
        _ => return false,
    };
    on_one_line(status) == message
}
