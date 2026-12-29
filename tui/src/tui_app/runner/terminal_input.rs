use crossterm::event::{Event as TermEvent, KeyCode, KeyEventKind};
use ratatui::layout::Rect;
use tokio::sync::mpsc;

use super::AppEventLoop;
use super::file_index_refresh::maybe_scan_file_index;
use crate::tui_app::connect_actions::spawn_connect_current;
use crate::tui_app::input::{UiAction, handle_key};
use crate::tui_app::input_clipboard::handle_paste;
use crate::tui_app::pointer::handle_mouse;
use crate::tui_app::runner_support::drain_and_coalesce_events;

impl AppEventLoop {
    pub(super) async fn apply_terminal_events(
        &mut self,
        first: TermEvent,
        terminal_events: &mut mpsc::Receiver<TermEvent>,
    ) {
        for event in drain_and_coalesce_events(first, terminal_events) {
            let typed_command_before = self.state.composer.holds_command();
            let (action, changed) = self.interpret_terminal_event(event);
            self.state.composer.reopen_popup_after_edit();
            maybe_scan_file_index(&mut self.state, &self.local_cwd, &self.bg_tx);
            if !typed_command_before && self.state.composer.holds_command() {
                self.start_harness_for_its_commands();
            }
            if matches!(action, UiAction::None) {
                self.dirty |= changed;
                continue;
            }
            self.apply_action(action).await;
            if self.quitting.is_cancelled() {
                break;
            }
        }
    }

    fn start_harness_for_its_commands(&mut self) {
        let can_start = self.active.is_none()
            && !self.state.session_is_starting()
            && self.state.session.branch_point.is_none()
            && !self.state.session.harness.is_empty();
        if can_start {
            spawn_connect_current(&self.store, &self.local_cwd, &mut self.state, &self.sess_tx);
            self.state.session.started_for_commands = true;
            self.dirty = true;
        }
    }

    fn interpret_terminal_event(&mut self, event: TermEvent) -> (UiAction, bool) {
        match event {
            TermEvent::Resize(width, height) => {
                self.metrics.screen_area = Rect::new(0, 0, width, height);
                self.force_full_redraw = true;
                (UiAction::None, true)
            }
            TermEvent::FocusGained => {
                self.force_full_redraw = true;
                (UiAction::None, true)
            }
            TermEvent::Paste(text) => {
                self.state.close_refusal();
                handle_paste(&mut self.state, &text);
                (UiAction::None, true)
            }
            TermEvent::Mouse(mouse) => {
                handle_mouse(&mut self.state, mouse, &self.metrics, &mut self.pointer)
            }
            TermEvent::Key(key) if key.kind != KeyEventKind::Release => {
                self.state.close_refusal();
                if key.code != KeyCode::Enter {
                    self.state.session.asked_to_leave_for = None;
                }
                (handle_key(&mut self.state, key, &self.metrics), true)
            }
            _ => (UiAction::None, false),
        }
    }
}
