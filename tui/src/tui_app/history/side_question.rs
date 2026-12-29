use std::sync::Arc;

use acpc_core::handoff::{SideQuestion, answer_side_question};
use acpc_core::local_events::branch::BranchPoint;
use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use tokio_util::sync::{CancellationToken, DropGuard};
use uuid::Uuid;

use crate::strings::overlays;
use crate::tui_app::actions::{IdleActionContext, open_connect};
use crate::tui_app::markdown::{render_markdown_wrapped, wrap_words};
use crate::tui_app::overlay_state::Overlay;
use crate::tui_app::render::spinner_frame;
use crate::tui_app::research::lines::plain_lines;
use crate::tui_app::session_ops::SessionBgResult;
use crate::tui_app::state::TuiState;
use crate::tui_app::theme::{accent_style, err_style, text_muted_style};
use crate::tui_app::ui_chrome::{HitMap, ScrollZone, render_dock_chrome, render_scrollbar};

const SIDE_MARGIN: u16 = 1;
const ANSWER_INDENT: &str = "  ";

pub(crate) enum SideAnswerProgress {
    Text(String),
    Finished(String),
    Failed(String),
}

#[derive(Clone)]
enum SideQuestionStatus {
    Running,
    Answered,
    Failed(String),
}

#[derive(Clone)]
pub(crate) struct SideQuestionView {
    id: Uuid,
    harness: String,
    question: String,
    answer: String,
    status: SideQuestionStatus,
    pub scroll: usize,
    _stops_when_closed: Arc<DropGuard>,
}

impl SideQuestionView {
    pub(crate) fn is_running(&self) -> bool {
        matches!(self.status, SideQuestionStatus::Running)
    }
}

pub(crate) fn ask_side_question(ctx: &mut IdleActionContext<'_>, question: String) {
    let session = &ctx.state.session;
    let harness = session.harness.clone();
    if harness.is_empty() {
        open_connect(ctx.store, ctx.bg_tx, ctx.state, false);
        return;
    }
    let conversation = session.logical_session_id.map(BranchPoint::end_of);
    let model = session.controls.current_model.clone();
    let folder = session.local_cwd.clone();
    let id = Uuid::new_v4();
    let closed = CancellationToken::new();
    ctx.state.overlay.overlay = Some(Overlay::SideQuestion(SideQuestionView {
        id,
        harness: harness.clone(),
        question: question.clone(),
        answer: String::new(),
        status: SideQuestionStatus::Running,
        scroll: 0,
        _stops_when_closed: Arc::new(closed.clone().drop_guard()),
    }));
    let store = ctx.store.clone();
    let results = ctx.sess_tx.clone();
    tokio::spawn(async move {
        let report = |progress| {
            let _ = results.send(SessionBgResult::SideAnswer { id, progress });
        };
        let side = SideQuestion {
            store: &store,
            conversation,
            harness_id: &harness,
            model_id: model.as_deref(),
            local_cwd: &folder,
            question: &question,
        };
        let answering = answer_side_question(side, |text| report(SideAnswerProgress::Text(text)));
        if let Some(answered) = Box::pin(closed.run_until_cancelled(answering)).await {
            report(match answered {
                Ok(text) => SideAnswerProgress::Finished(text),
                Err(error) => SideAnswerProgress::Failed(format!("{error:#}")),
            });
        }
    });
}

pub(crate) fn show_side_answer(state: &mut TuiState, id: Uuid, progress: SideAnswerProgress) {
    let Some(Overlay::SideQuestion(view)) = &mut state.overlay.overlay else {
        return;
    };
    if view.id != id {
        return;
    }
    match progress {
        SideAnswerProgress::Text(text) => view.answer = text,
        SideAnswerProgress::Finished(text) => {
            view.answer = text;
            view.status = SideQuestionStatus::Answered;
        }
        SideAnswerProgress::Failed(error) => view.status = SideQuestionStatus::Failed(error),
    }
}

fn view_lines(state: &TuiState, view: &SideQuestionView, width: usize) -> Vec<Line<'static>> {
    let text_width = width.saturating_sub(ANSWER_INDENT.len()).max(1);
    let indented = |text: &str, style: Style| {
        wrap_words(text, text_width)
            .into_iter()
            .map(move |row| Line::from(Span::styled(format!("{ANSWER_INDENT}{}", row.text), style)))
    };
    let question = indented(&view.question, text_muted_style());
    let answer = plain_lines(render_markdown_wrapped(&view.answer, width).lines);
    let status = match &view.status {
        SideQuestionStatus::Running => {
            let working = t!(overlays::SIDE_QUESTION_WORKING);
            let text = format!("{} {working}", spinner_frame(state));
            Some(indented(&text, accent_style()))
        }
        SideQuestionStatus::Answered => None,
        SideQuestionStatus::Failed(error) => {
            let message = t!(overlays::SIDE_QUESTION_FAILED, error = error);
            Some(indented(&message, err_style()))
        }
    };
    question
        .chain([Line::default()])
        .chain(answer)
        .chain(status.into_iter().flatten())
        .collect()
}

pub(crate) fn render_side_question(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    view: &SideQuestionView,
    hit_map: &mut HitMap,
) {
    let width = area.width.saturating_sub(2 * SIDE_MARGIN);
    let lines = view_lines(state, view, usize::from(width));
    let inner = render_dock_chrome(
        frame,
        area,
        u16::try_from(lines.len())
            .unwrap_or(u16::MAX)
            .saturating_add(2),
        &t!(overlays::SIDE_QUESTION_TITLE, harness = view.harness),
        &t!(overlays::SIDE_QUESTION_HINT),
        hit_map,
    );
    hit_map.push_scroll_zone(inner, ScrollZone::OverlayList);
    let visible = usize::from(inner.height);
    let total = lines.len();
    let start = view.scroll.min(total.saturating_sub(visible));
    let shown: Vec<Line<'static>> = lines.into_iter().skip(start).take(visible).collect();
    let text_area = Rect::new(inner.x + SIDE_MARGIN, inner.y, width, inner.height);
    frame.render_widget(Paragraph::new(shown), text_area);
    let is_dragged = state.viewport.active_scrollbar_drag == Some(ScrollZone::OverlayList);
    if let Some(bar) = render_scrollbar(frame, inner, total, visible, start, is_dragged) {
        hit_map.push_scrollbar(ScrollZone::OverlayList, bar);
    }
}
