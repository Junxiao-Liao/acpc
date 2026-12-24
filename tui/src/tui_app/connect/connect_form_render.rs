use std::borrow::Cow;

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::style::{Color, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;
use rust_i18n::t;
use unicode_width::UnicodeWidthStr;

pub(crate) use super::connect_consent_render::{render_connect_login_view, render_consent_view};
use crate::strings::{app, connect};
use crate::tui_app::background::PendingOpKind;
use crate::tui_app::overlay_state::{HarnessForm, HarnessFormSlot};
use crate::tui_app::render::spinner_frame;
use crate::tui_app::state::TuiState;
use crate::tui_app::text_input::TextInput;
use crate::tui_app::theme::{
    accent_color, err_color, err_style, ok_color, ok_style, row_focus_bg, surface_bg,
    text_faint_color, text_muted_color, text_muted_style, tool_color, warn_color,
};
use crate::tui_app::ui_chrome::{
    HitMap, HitTarget, button_span, full_row, panel_block, styled_field_row,
};

const FIELD_LABEL_WIDTH: usize = 18;
const FIELD_VALUE_OFFSET: u16 = 20;

pub(crate) fn render_harness_form_view(
    frame: &mut Frame<'_>,
    area: Rect,
    state: &TuiState,
    form: &HarnessForm,
    hit_map: &mut HitMap,
) {
    let title = match &form.original_id {
        Some(id) => t!(connect::FORM_TITLE_EDIT, id = id).into_owned(),
        None => t!(connect::FORM_TITLE_ADD).into_owned(),
    };
    let block = panel_block(&title, true);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    if inner.height < 4 || inner.width < 20 {
        return;
    }

    let mut rows = HarnessFormRows {
        form,
        focused_slot: form.focused_slot(),
        inner,
        scroll: form_scroll(form, inner.height as usize),
        field_width: (inner.width as usize).saturating_sub(24).max(12),
        lines: Vec::new(),
        hit_map,
    };
    rows.push_intro();
    rows.push_command_row();
    rows.push_model_row();
    rows.push_login_row();
    rows.lines.push(Line::raw(""));
    rows.push_advanced_toggle();
    if form.show_advanced {
        rows.push_id_row();
        rows.push_environment_row();
        rows.push_consumer_subscription_row();
    }
    rows.lines.push(Line::raw(""));
    rows.push_buttons(state);
    rows.push_result_lines();
    rows.render(frame);
}

fn form_action_row(form: &HarnessForm) -> usize {
    if form.show_advanced { 11 } else { 8 }
}

fn form_scroll(form: &HarnessForm, viewport: usize) -> usize {
    let action_row = form_action_row(form);
    let focused_row = match form.focused_slot() {
        HarnessFormSlot::CommandLine => 2,
        HarnessFormSlot::DefaultModel => 3,
        HarnessFormSlot::Login => 4,
        HarnessFormSlot::ToggleAdvanced => 6,
        HarnessFormSlot::IdOverride => 7,
        HarnessFormSlot::Env => 8,
        HarnessFormSlot::ConsumerSub => 9,
        HarnessFormSlot::Probe | HarnessFormSlot::Save | HarnessFormSlot::Cancel => action_row,
    };
    let extra_rows =
        usize::from(form.probe_status.is_some()) * 2 + usize::from(!form.error.is_empty()) * 2;
    let total_rows = action_row + 1 + extra_rows;
    let max_scroll = total_rows.saturating_sub(viewport);
    focused_row
        .saturating_sub(viewport.saturating_sub(1))
        .min(max_scroll)
}

struct HarnessFormRows<'a> {
    form: &'a HarnessForm,
    focused_slot: HarnessFormSlot,
    inner: Rect,
    scroll: usize,
    field_width: usize,
    lines: Vec<Line<'static>>,
    hit_map: &'a mut HitMap,
}

impl HarnessFormRows<'_> {
    fn background(&self, slot: HarnessFormSlot) -> Color {
        if self.focused_slot == slot {
            row_focus_bg()
        } else {
            surface_bg()
        }
    }

    fn input_spans(
        &self,
        slot: HarnessFormSlot,
        input: &TextInput,
        placeholder: &str,
    ) -> Vec<Span<'static>> {
        input.render_spans(
            self.focused_slot == slot,
            placeholder,
            false,
            self.field_width,
            self.background(slot),
        )
    }

    fn push_targeted_line(&mut self, line: Line<'static>, target: HitTarget) {
        if let Some(rect) = form_row_rect(self.inner, self.lines.len(), self.scroll) {
            self.hit_map.push_target(rect, target);
        }
        self.lines.push(line);
    }

    fn push_field_row(
        &mut self,
        slot: HarnessFormSlot,
        field_index: usize,
        label: &str,
        value_spans: Vec<Span<'static>>,
        hint: &str,
    ) {
        let line = styled_field_row(
            self.focused_slot == slot,
            self.inner.width as usize,
            label,
            FIELD_LABEL_WIDTH,
            value_spans,
            hint,
        );
        self.push_targeted_line(line, HitTarget::FormField(field_index));
    }

    fn push_intro(&mut self) {
        let fallback_intro = t!(connect::FORM_INTRO);
        let intro = if self.form.hint.is_empty() {
            fallback_intro.as_ref()
        } else {
            self.form.hint.trim_start()
        };
        self.lines.push(Line::from(Span::styled(
            format!("  {intro}"),
            text_muted_style(),
        )));
        self.lines.push(Line::raw(""));
    }

    fn push_command_row(&mut self) {
        let slot = HarnessFormSlot::CommandLine;
        let mut spans = self.input_spans(
            slot,
            &self.form.command_line,
            t!(connect::FORM_COMMAND_PLACEHOLDER).as_ref(),
        );
        let derived = self.form.derived_id();
        let hint = if derived.is_empty() {
            t!(connect::FORM_REQUIRED)
        } else {
            spans.push(Span::styled(
                t!(connect::FORM_DERIVED_ID, id = derived),
                ok_style().bg(self.background(slot)),
            ));
            Cow::Borrowed("")
        };
        self.push_field_row(
            slot,
            0,
            t!(connect::FORM_FIELD_COMMAND).as_ref(),
            spans,
            hint.as_ref(),
        );
    }

    fn push_model_row(&mut self) {
        let slot = HarnessFormSlot::DefaultModel;
        let spans = self.input_spans(
            slot,
            &self.form.default_model,
            t!(connect::FORM_MODEL_PLACEHOLDER).as_ref(),
        );
        let discovered = self.form.probed_models.len();
        let hint = if discovered > 0 {
            t!(connect::FORM_PICK_DISCOVERED, count = discovered)
        } else {
            t!(connect::FORM_MODEL_HINT)
        };
        self.push_field_row(
            slot,
            1,
            t!(connect::FORM_FIELD_DEFAULT_MODEL).as_ref(),
            spans,
            hint.as_ref(),
        );
    }

    fn push_login_row(&mut self) {
        let slot = HarnessFormSlot::Login;
        let spans = self.input_spans(
            slot,
            &self.form.login,
            t!(connect::FORM_LOGIN_PLACEHOLDER).as_ref(),
        );
        self.push_field_row(slot, 4, t!(connect::FORM_FIELD_LOGIN).as_ref(), spans, "");
    }

    fn push_advanced_toggle(&mut self) {
        let arrow = if self.form.show_advanced {
            "▾"
        } else {
            "▸"
        };
        let line = full_row(
            self.focused_slot == HarnessFormSlot::ToggleAdvanced,
            self.inner.width as usize,
            &format!("{arrow} {}", t!(connect::FORM_ADVANCED_OPTIONS)),
            t!(connect::FORM_TOGGLE_HINT).as_ref(),
            tool_color(),
            text_faint_color(),
        );
        self.push_targeted_line(line, HitTarget::FormToggleAdvanced);
    }

    fn push_id_row(&mut self) {
        let slot = HarnessFormSlot::IdOverride;
        let spans = self.input_spans(
            slot,
            &self.form.id_override,
            t!(connect::FORM_ID_AUTO, id = self.form.derived_id()).as_ref(),
        );
        self.push_field_row(
            slot,
            2,
            t!(connect::FORM_FIELD_HARNESS_ID).as_ref(),
            spans,
            t!(connect::FORM_ID_HINT).as_ref(),
        );
    }

    fn push_environment_row(&mut self) {
        let slot = HarnessFormSlot::Env;
        let spans = self.input_spans(
            slot,
            &self.form.env,
            t!(connect::FORM_ENV_PLACEHOLDER).as_ref(),
        );
        self.push_field_row(
            slot,
            3,
            t!(connect::FORM_FIELD_ENVIRONMENT).as_ref(),
            spans,
            "",
        );
    }

    fn push_consumer_subscription_row(&mut self) {
        let slot = HarnessFormSlot::ConsumerSub;
        let (text, color) = if self.form.consumer_subscription {
            (t!(connect::FORM_CONSUMER_YES), warn_color())
        } else {
            (t!(connect::FORM_CONSUMER_NO), text_muted_color())
        };
        let value = Span::styled(text, Style::default().fg(color).bg(self.background(slot)));
        self.push_field_row(
            slot,
            5,
            t!(connect::FORM_FIELD_CONSUMER_SUB).as_ref(),
            vec![value],
            t!(connect::FORM_CONSUMER_TOGGLE_HINT).as_ref(),
        );
    }

    fn push_buttons(&mut self, state: &TuiState) {
        let probe_label = match state.pending_op_kind() {
            Some(PendingOpKind::ProbingHarness(_)) => {
                t!(app::PROBING, spin = spinner_frame(state))
            }
            _ => t!(app::PROBE),
        };
        let save_label = match state.pending_op_kind() {
            Some(PendingOpKind::SavingHarness) => {
                t!(connect::FORM_SAVING, spin = spinner_frame(state))
            }
            _ => t!(app::SAVE),
        };
        let buttons = [
            (
                HarnessFormSlot::Probe,
                probe_label,
                tool_color(),
                HitTarget::FormProbeButton,
            ),
            (
                HarnessFormSlot::Save,
                save_label,
                accent_color(),
                HitTarget::FormSaveButton,
            ),
            (
                HarnessFormSlot::Cancel,
                t!(app::CANCEL),
                text_muted_color(),
                HitTarget::FormCancelButton,
            ),
        ];
        let row_rect = form_row_rect(self.inner, self.lines.len(), self.scroll);
        let mut x = self.inner.x;
        let mut spans = Vec::new();
        for (slot, label, color, target) in buttons {
            let button = button_span(label.as_ref(), self.focused_slot == slot, color);
            let width = button.content.as_ref().width() as u16;
            x += 2;
            if let Some(rect) = row_rect {
                self.hit_map
                    .push_target(Rect::new(x, rect.y, width, 1), target);
            }
            x += width;
            spans.push(Span::raw("  "));
            spans.push(button);
        }
        self.lines.push(Line::from(spans));
    }

    fn push_result_lines(&mut self) {
        if let Some(probe) = &self.form.probe_status {
            let (message, color) = match probe {
                Ok(summary) => (format!("  ✓ {summary}"), ok_color()),
                Err(error) => (format!("  × {error}"), err_color()),
            };
            self.lines.push(Line::raw(""));
            self.lines.push(Line::from(Span::styled(
                message,
                Style::default().fg(color),
            )));
        }
        if !self.form.error.is_empty() {
            self.lines.push(Line::raw(""));
            self.lines.push(Line::from(Span::styled(
                format!("  × {}", self.form.error),
                err_style(),
            )));
        }
    }

    fn cursor_input(&self) -> Option<(&TextInput, usize)> {
        let form = self.form;
        match self.focused_slot {
            HarnessFormSlot::CommandLine => Some((&form.command_line, 2)),
            HarnessFormSlot::DefaultModel => Some((&form.default_model, 3)),
            HarnessFormSlot::Login => Some((&form.login, 4)),
            HarnessFormSlot::IdOverride if form.show_advanced => Some((&form.id_override, 7)),
            HarnessFormSlot::Env if form.show_advanced => Some((&form.env, 8)),
            _ => None,
        }
    }

    fn cursor_position(&self) -> Option<(u16, u16)> {
        let (input, logical_row) = self.cursor_input()?;
        let rect = form_row_rect(self.inner, logical_row, self.scroll)?;
        let cursor_x = rect
            .x
            .saturating_add(FIELD_VALUE_OFFSET + input.cursor_visual_col(self.field_width) as u16);
        (cursor_x < rect.x.saturating_add(rect.width)).then_some((cursor_x, rect.y))
    }

    fn render(self, frame: &mut Frame<'_>) {
        if let Some(position) = self.cursor_position() {
            frame.set_cursor_position(position);
        }
        let visible_lines: Vec<Line<'static>> = self
            .lines
            .into_iter()
            .skip(self.scroll)
            .take(self.inner.height as usize)
            .collect();
        frame.render_widget(Paragraph::new(visible_lines), self.inner);
    }
}

fn form_row_rect(inner: Rect, logical_row: usize, scroll: usize) -> Option<Rect> {
    if logical_row < scroll || logical_row >= scroll + inner.height as usize {
        return None;
    }
    Some(Rect::new(
        inner.x,
        inner.y + (logical_row - scroll) as u16,
        inner.width,
        1,
    ))
}
