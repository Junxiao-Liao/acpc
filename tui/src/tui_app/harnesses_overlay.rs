use std::collections::BTreeMap;

use acpc_core::{Harness, RegistryResolution};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};

use crate::tui_app::input::UiAction;
use crate::tui_app::overlay_state::{HarnessForm, HarnessesOverlay, RunnerConsent};
use crate::tui_app::render_overlays::{section, selectable_row};
use crate::tui_app::theme::{
    ACCENT, ERR_COLOR, OK_COLOR, ROW_FOCUS_BG, TEXT, TEXT_FAINT, TEXT_MUTED, TOOL_COLOR,
    USER_COLOR, WARN_COLOR,
};

const MAX_VISIBLE_REGISTRY: usize = 8;

pub fn render_harnesses(ov: &HarnessesOverlay) -> (String, Vec<Line<'static>>) {
    if let Some(consent) = &ov.pending_consent {
        return render_runner_consent(consent);
    }
    if let Some(form) = &ov.form {
        return render_harness_form(form);
    }
    let title = if ov.first_run {
        " Welcome to acpc · Configure Local ACP Harnesses ".to_owned()
    } else {
        " Local ACP Harnesses (Enter select/add · t test · e edit · d del · s sync · / filter · n new) "
            .to_owned()
    };
    let mut lines = Vec::new();
    if ov.first_run {
        lines.push(Line::from(Span::styled(
            "  No built-in harnesses are bundled. Sync the official ACP Registry or add a local command below.",
            Style::default().fg(TEXT_MUTED),
        )));
        lines.push(Line::raw(""));
    }

    lines.push(section("Configured Harnesses (t test · e edit · d delete)"));
    if ov.configured.is_empty() {
        lines.push(Line::from(Span::styled(
            "  (none yet)",
            Style::default().fg(TEXT_FAINT),
        )));
    }
    let mut row_idx = 0usize;
    for (id, harness) in &ov.configured {
        let selected = row_idx == ov.selected;
        let is_default = ov.default_lead.as_deref() == Some(id.as_str());
        let cmd_str = format_cmd(&harness.command, &harness.args);
        let mut badges = String::new();
        if is_default {
            badges.push_str(" [default]");
        }
        if harness.consumer_subscription {
            badges.push_str(" [consumer-sub]");
        }
        lines.push(selectable_row(
            selected,
            format!("{id}{badges}"),
            cmd_str,
            if is_default { OK_COLOR } else { TEXT },
        ));
        row_idx += 1;
    }

    lines.push(Line::raw(""));
    let sync_heading = match ov.registry_synced_at_ms {
        Some(_) => format!(
            "ACP Registry ({} cached · local PATH first · press s to refresh)",
            ov.registry_agents.len()
        ),
        None => "ACP Registry (not synced · zero automatic network calls)".to_owned(),
    };
    lines.push(section(&sync_heading));

    let sync_selected = row_idx == ov.selected;
    let sync_label = if ov.registry_synced_at_ms.is_some() {
        "⟳ Refresh official ACP Registry".to_owned()
    } else {
        "⟳ Sync official ACP Registry".to_owned()
    };
    lines.push(selectable_row(
        sync_selected,
        sync_label,
        "cdn.agentclientprotocol.com".to_owned(),
        ACCENT,
    ));
    row_idx += 1;

    if ov.filtering || !ov.filter.is_empty() {
        let cursor = if ov.filtering { "▌" } else { "" };
        lines.push(Line::from(vec![
            Span::styled("  Filter (/): ", Style::default().fg(ACCENT)),
            Span::styled(
                format!("{}{cursor}", ov.filter),
                Style::default().fg(USER_COLOR),
            ),
        ]));
    }

    let reg_list = ov.filtered_registry();
    let reg_start_row = row_idx;
    if ov.registry_synced_at_ms.is_some() && reg_list.is_empty() {
        let empty_msg = if ov.filter.is_empty() {
            "  All synced registry agents are already configured."
        } else {
            "  No synced registry agents match the filter."
        };
        lines.push(Line::from(Span::styled(
            empty_msg,
            Style::default().fg(TEXT_FAINT),
        )));
    } else if !reg_list.is_empty() {
        let reg_cursor = ov.selected.saturating_sub(reg_start_row);
        let window_start = if ov.selected >= reg_start_row && reg_cursor >= MAX_VISIBLE_REGISTRY {
            reg_cursor + 1 - MAX_VISIBLE_REGISTRY
        } else {
            0
        };
        for (offset, agent) in reg_list
            .iter()
            .skip(window_start)
            .take(MAX_VISIBLE_REGISTRY)
            .enumerate()
        {
            let abs_idx = reg_start_row + window_start + offset;
            let selected = abs_idx == ov.selected;
            let (badge, right, color) = match &agent.resolution {
                RegistryResolution::LocalBinary { command, args } => {
                    ("[PATH]", format_cmd(command, args), OK_COLOR)
                }
                RegistryResolution::PackageRunner {
                    runner,
                    command,
                    args,
                    runner_available,
                    ..
                } => {
                    let tag = if *runner_available {
                        match runner.as_str() {
                            "uvx" => "[uvx · consent]",
                            _ => "[npx · consent]",
                        }
                    } else {
                        match runner.as_str() {
                            "uvx" => "[uvx missing]",
                            _ => "[npx missing]",
                        }
                    };
                    (tag, format_cmd(command, args), WARN_COLOR)
                }
                RegistryResolution::Unavailable {
                    expected_binary, ..
                } => {
                    let info = expected_binary
                        .as_deref()
                        .map(|bin| format!("install '{bin}' locally"))
                        .or_else(|| agent.website.clone())
                        .or_else(|| agent.repository.clone())
                        .unwrap_or_else(|| "manual setup".to_owned());
                    ("[install]", info, TEXT_FAINT)
                }
            };
            lines.push(selectable_row(
                selected,
                format!("+ {} {badge}", agent.id),
                format!("{} · {right}", agent.name),
                color,
            ));
        }
        if reg_list.len() > MAX_VISIBLE_REGISTRY {
            lines.push(Line::from(Span::styled(
                format!(
                    "  Showing {} of {} registry agents (press / to filter)",
                    MAX_VISIBLE_REGISTRY.min(reg_list.len().saturating_sub(window_start)),
                    reg_list.len()
                ),
                Style::default().fg(TEXT_FAINT),
            )));
        }
    }
    row_idx += reg_list.len();

    lines.push(Line::raw(""));
    let add_selected = row_idx == ov.selected;
    lines.push(selectable_row(
        add_selected,
        "+ Add custom local ACP harness...".to_owned(),
        "command, args, env, login, test".to_owned(),
        TOOL_COLOR,
    ));

    if !ov.status.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  {}", ov.status),
            Style::default().fg(if ov.status_is_error {
                ERR_COLOR
            } else {
                OK_COLOR
            }),
        )));
    }
    (title, lines)
}

fn render_runner_consent(consent: &RunnerConsent) -> (String, Vec<Line<'static>>) {
    let cmd = format_cmd(&consent.command, &consent.args);
    let mut lines = vec![
        Line::raw(""),
        Line::from(Span::styled(
            format!(
                "  '{}' ({}) was not found as a local binary on PATH.",
                consent.id, consent.name
            ),
            Style::default().fg(TEXT).add_modifier(Modifier::BOLD),
        )),
        Line::raw(""),
        Line::from(Span::styled(
            format!(
                "  Adding it will configure {} to download and execute package '{}':",
                consent.runner, consent.package
            ),
            Style::default().fg(WARN_COLOR),
        )),
        Line::raw(""),
        Line::from(vec![
            Span::styled("  Command: ", Style::default().fg(TEXT_MUTED)),
            Span::styled(cmd, Style::default().fg(USER_COLOR)),
        ]),
    ];
    if !consent.runner_available {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  Warning: '{}' was not found on PATH.", consent.runner),
            Style::default().fg(ERR_COLOR),
        )));
    }
    lines.push(Line::raw(""));
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            " [ Confirm & Add (y / Enter) ] ",
            Style::default()
                .fg(Color::Black)
                .bg(ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::raw("   "),
        Span::styled(" [ Cancel (n / Esc) ] ", Style::default().fg(TEXT_MUTED)),
    ]));
    (
        format!(" Confirm {} Package Runner Consent ", consent.runner),
        lines,
    )
}

fn render_harness_form(form: &HarnessForm) -> (String, Vec<Line<'static>>) {
    let heading = match &form.original_id {
        Some(id) => {
            format!(" Edit Harness '{id}' (Tab/↑↓ move · Ctrl+T test · Enter save · Esc back) ")
        }
        None => {
            " Add Local ACP Harness (Tab/↑↓ move · Ctrl+T test · Enter save · Esc back) ".to_owned()
        }
    };
    let rows: [(&str, String); 6] = [
        ("Harness ID", form.id.clone()),
        ("Command", form.command.clone()),
        ("Arguments", form.args.clone()),
        ("Env (K=V, ...)", form.env.clone()),
        ("Login command", form.login.clone()),
        (
            "Consumer sub",
            if form.consumer_subscription {
                "[x] Yes (shows ToS warning as worker)".to_owned()
            } else {
                "[ ] No (API / local)".to_owned()
            },
        ),
    ];
    let mut lines = vec![Line::raw("")];
    if !form.hint.is_empty() {
        lines.push(Line::from(Span::styled(
            format!("  {}", form.hint),
            Style::default().fg(TEXT_MUTED),
        )));
        lines.push(Line::raw(""));
    }
    for (idx, (label, val)) in rows.iter().enumerate() {
        let active = form.focused == idx;
        let bg = if active { ROW_FOCUS_BG } else { Color::Reset };
        let marker = if active { "› " } else { "  " };
        let display = if val.is_empty() && idx < 5 {
            "(empty)".to_owned()
        } else {
            val.clone()
        };
        let val_color = if val.is_empty() && idx < 5 {
            TEXT_FAINT
        } else if active {
            USER_COLOR
        } else {
            TEXT
        };
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(ACCENT).bg(bg)),
            Span::styled(
                format!("{label:<16}"),
                Style::default().fg(TEXT_MUTED).bg(bg),
            ),
            Span::styled(display, Style::default().fg(val_color).bg(bg)),
        ]));
    }
    lines.push(Line::raw(""));
    let test_focused = form.focused == 6;
    let save_focused = form.focused == 7;
    lines.push(Line::from(vec![
        Span::raw("  "),
        Span::styled(
            " [ Test ACP Handshake ] ",
            if test_focused {
                Style::default()
                    .fg(Color::Black)
                    .bg(TOOL_COLOR)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(TOOL_COLOR)
            },
        ),
        Span::raw("   "),
        Span::styled(
            " [ Save Harness ] ",
            if save_focused {
                Style::default()
                    .fg(Color::Black)
                    .bg(ACCENT)
                    .add_modifier(Modifier::BOLD)
            } else {
                Style::default().fg(ACCENT)
            },
        ),
    ]));
    if let Some(probe) = &form.probe_status {
        lines.push(Line::raw(""));
        let (msg, color) = match probe {
            Ok(summary) => (format!("  ✓ {summary}"), OK_COLOR),
            Err(err) => (format!("  ✗ Handshake failed: {err}"), ERR_COLOR),
        };
        lines.push(Line::from(Span::styled(msg, Style::default().fg(color))));
    }
    if !form.error.is_empty() {
        lines.push(Line::raw(""));
        lines.push(Line::from(Span::styled(
            format!("  {}", form.error),
            Style::default().fg(ERR_COLOR),
        )));
    }
    (heading, lines)
}

pub fn handle_harnesses_key(
    ov: &mut HarnessesOverlay,
    key: KeyEvent,
    keep_overlay: &mut bool,
) -> UiAction {
    if let Some(consent) = ov.pending_consent.clone() {
        return match key.code {
            KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                ov.pending_consent = None;
                UiAction::SaveHarness {
                    original_id: None,
                    id: consent.id,
                    harness: Harness {
                        command: consent.command,
                        args: consent.args,
                        env: BTreeMap::new(),
                        login: None,
                        consumer_subscription: false,
                    },
                }
            }
            KeyCode::Char('n') | KeyCode::Char('N') => {
                ov.pending_consent = None;
                UiAction::None
            }
            _ => UiAction::None,
        };
    }
    if let Some(form) = &mut ov.form {
        return handle_harness_form_key(form, key);
    }
    if ov.filtering {
        return match key.code {
            KeyCode::Enter => {
                ov.filtering = false;
                ov.selected = ov.selected.min(ov.total_rows().saturating_sub(1));
                UiAction::None
            }
            KeyCode::Backspace => {
                ov.filter.pop();
                ov.selected = ov.selected.min(ov.total_rows().saturating_sub(1));
                UiAction::None
            }
            KeyCode::Char(ch) => {
                ov.filter.push(ch);
                ov.selected = ov.configured.len() + 1;
                UiAction::None
            }
            _ => UiAction::None,
        };
    }

    let total = ov.total_rows();
    let cfg_len = ov.configured.len();
    let sync_row = cfg_len;
    let reg_start = cfg_len + 1;
    let reg_list: Vec<_> = ov.filtered_registry().into_iter().cloned().collect();
    match key.code {
        KeyCode::Up => {
            ov.selected = ov.selected.saturating_sub(1);
            UiAction::None
        }
        KeyCode::Down => {
            if ov.selected + 1 < total {
                ov.selected += 1;
            }
            UiAction::None
        }
        KeyCode::Char('/') => {
            ov.filtering = true;
            UiAction::None
        }
        KeyCode::Char('s') => UiAction::SyncRegistry,
        KeyCode::Char('n') => {
            ov.form = Some(Box::new(HarnessForm::empty()));
            UiAction::None
        }
        KeyCode::Char('e') => {
            if let Some((id, harness)) = ov.configured.get(ov.selected) {
                ov.form = Some(Box::new(HarnessForm::from_existing(id, harness)));
            }
            UiAction::None
        }
        KeyCode::Char('t') => {
            if let Some((id, harness)) = ov.configured.get(ov.selected) {
                return UiAction::ProbeHarness {
                    label: id.clone(),
                    harness: harness.clone(),
                    in_form: false,
                };
            }
            UiAction::None
        }
        KeyCode::Char('d') | KeyCode::Delete => {
            if let Some((id, _)) = ov.configured.get(ov.selected) {
                return UiAction::DeleteHarness(id.clone());
            }
            UiAction::None
        }
        KeyCode::Enter => {
            if ov.selected < cfg_len {
                let id = ov.configured[ov.selected].0.clone();
                *keep_overlay = false;
                UiAction::SelectDefaultHarness(id)
            } else if ov.selected == sync_row {
                UiAction::SyncRegistry
            } else if ov.selected < reg_start + reg_list.len() {
                let agent = &reg_list[ov.selected - reg_start];
                match &agent.resolution {
                    RegistryResolution::LocalBinary { command, args } => UiAction::SaveHarness {
                        original_id: None,
                        id: agent.id.clone(),
                        harness: Harness {
                            command: command.clone(),
                            args: args.clone(),
                            env: BTreeMap::new(),
                            login: None,
                            consumer_subscription: false,
                        },
                    },
                    RegistryResolution::PackageRunner {
                        runner,
                        package,
                        command,
                        args,
                        runner_available,
                    } => {
                        ov.pending_consent = Some(Box::new(RunnerConsent {
                            id: agent.id.clone(),
                            name: agent.name.clone(),
                            runner: runner.clone(),
                            package: package.clone(),
                            command: command.clone(),
                            args: args.clone(),
                            runner_available: *runner_available,
                        }));
                        UiAction::None
                    }
                    RegistryResolution::Unavailable { .. } => {
                        ov.form = Some(Box::new(HarnessForm::prefill_from_registry(agent)));
                        UiAction::None
                    }
                }
            } else {
                ov.form = Some(Box::new(HarnessForm::empty()));
                UiAction::None
            }
        }
        _ => UiAction::None,
    }
}

fn handle_harness_form_key(form: &mut HarnessForm, key: KeyEvent) -> UiAction {
    if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('t') {
        return trigger_form_probe(form);
    }
    let count = HarnessForm::field_count();
    match key.code {
        KeyCode::Tab | KeyCode::Down => {
            form.focused = (form.focused + 1) % count;
            UiAction::None
        }
        KeyCode::BackTab | KeyCode::Up => {
            form.focused = (form.focused + count - 1) % count;
            UiAction::None
        }
        KeyCode::Left if form.focused == 7 => {
            form.focused = 6;
            UiAction::None
        }
        KeyCode::Right if form.focused == 6 => {
            form.focused = 7;
            UiAction::None
        }
        KeyCode::Char(' ') | KeyCode::Left | KeyCode::Right if form.focused == 5 => {
            form.consumer_subscription = !form.consumer_subscription;
            UiAction::None
        }
        KeyCode::Enter => {
            if form.focused < 6 {
                form.focused += 1;
                return UiAction::None;
            }
            if form.focused == 6 {
                return trigger_form_probe(form);
            }
            match form.to_harness() {
                Ok((id, harness)) => {
                    form.error.clear();
                    UiAction::SaveHarness {
                        original_id: form.original_id.clone(),
                        id,
                        harness,
                    }
                }
                Err(message) => {
                    form.error = message;
                    UiAction::None
                }
            }
        }
        KeyCode::Backspace => {
            if let Some(target) = form_text_mut(form) {
                target.pop();
            }
            UiAction::None
        }
        KeyCode::Char(ch) => {
            if let Some(target) = form_text_mut(form) {
                target.push(ch);
            }
            UiAction::None
        }
        _ => UiAction::None,
    }
}

fn trigger_form_probe(form: &mut HarnessForm) -> UiAction {
    match form.to_harness() {
        Ok((id, harness)) => {
            form.error.clear();
            UiAction::ProbeHarness {
                label: id,
                harness,
                in_form: true,
            }
        }
        Err(message) => {
            form.error = message;
            UiAction::None
        }
    }
}

fn form_text_mut(form: &mut HarnessForm) -> Option<&mut String> {
    match form.focused {
        0 => Some(&mut form.id),
        1 => Some(&mut form.command),
        2 => Some(&mut form.args),
        3 => Some(&mut form.env),
        4 => Some(&mut form.login),
        _ => None,
    }
}

fn format_cmd(command: &str, args: &[String]) -> String {
    if args.is_empty() {
        command.to_owned()
    } else {
        format!("{command} {}", args.join(" "))
    }
}
