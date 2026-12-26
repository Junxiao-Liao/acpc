use std::time::{Duration, Instant};

use acpc_protocol::approvals::PermissionCard;
use uuid::Uuid;

use super::{TuiState, WorkersFocus};

const ANSWER_DELAY: Duration = Duration::from_millis(300);

#[derive(Default)]
pub(crate) struct PendingApprovals {
    pub cards: Vec<PermissionCard>,
    pub selected: usize,
    pub scroll: usize,
    pub answerable_from: Option<Instant>,
    pub focused_over_draft: bool,
}

impl PendingApprovals {
    pub(crate) fn current(&self) -> Option<&PermissionCard> {
        self.cards.first()
    }

    pub(crate) fn add(&mut self, card: PermissionCard) {
        self.cards.push(card);
        if self.cards.len() == 1 {
            self.show_current_afresh();
        }
    }

    pub(crate) fn remove(&mut self, decision_id: Uuid) {
        let shown = self.current().map(|card| card.decision_id);
        self.cards.retain(|card| card.decision_id != decision_id);
        if shown == Some(decision_id) {
            self.show_current_afresh();
        }
    }

    fn show_current_afresh(&mut self) {
        self.selected = 0;
        self.scroll = 0;
        self.focused_over_draft = false;
        self.answerable_from = None;
        self.delay_answers();
    }

    pub(crate) fn delay_answers(&mut self) {
        self.answerable_from = (!self.cards.is_empty()).then(|| Instant::now() + ANSWER_DELAY);
    }

    pub(crate) fn answers_delayed(&self) -> bool {
        self.answerable_from
            .is_some_and(|answerable_from| Instant::now() < answerable_from)
    }
}

impl TuiState {
    pub(crate) fn approval_has_focus(&self) -> bool {
        !self.overlay.approvals.cards.is_empty()
            && self.overlay.overlay.is_none()
            && self.streaming.workers_focus == WorkersFocus::None
            && (self.composer.editor.is_empty() || self.overlay.approvals.focused_over_draft)
    }

    pub(crate) fn focus_approval_over_draft(&mut self) -> bool {
        let covered_by_draft = !self.overlay.approvals.cards.is_empty()
            && !self.composer.editor.is_empty()
            && !self.overlay.approvals.focused_over_draft;
        if covered_by_draft {
            self.overlay.approvals.focused_over_draft = true;
            self.overlay.approvals.delay_answers();
        }
        covered_by_draft
    }
}
