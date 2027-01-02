use std::sync::PoisonError;
use std::sync::atomic::Ordering;

use serde_json::{Value, json};

use crate::fake_acp_runtime::Shared;

pub(crate) fn extract_subagent_update(text: &str) -> Option<Value> {
    let rest = text
        .strip_prefix("ACPC SUBAGENT UPDATE")
        .or_else(|| text.strip_prefix("ACPC SUBAGENT REVIEWS ARE STILL OPEN"))?;
    let body = strip_join_trailer(rest.trim());
    let mut outcomes = Vec::new();
    let mut reviews = Vec::new();
    let mut still_running = Vec::new();
    let mut section = "";
    let mut buffer: Vec<&str> = Vec::new();
    let flush = |section: &str,
                 lines: &mut Vec<&str>,
                 outcomes: &mut Vec<Value>,
                 reviews: &mut Vec<Value>,
                 still_running: &mut Vec<Value>| {
        match section {
            "outcomes" => outcomes.extend(parse_outcomes(lines)),
            "reviews" => reviews.extend(parse_reviews(lines)),
            "running" => still_running.extend(parse_running(lines)),
            _ => {}
        }
        lines.clear();
    };
    for line in body.lines() {
        match line {
            "## Outcomes" => {
                flush(
                    section,
                    &mut buffer,
                    &mut outcomes,
                    &mut reviews,
                    &mut still_running,
                );
                section = "outcomes";
            }
            "## Pending Reviews" => {
                flush(
                    section,
                    &mut buffer,
                    &mut outcomes,
                    &mut reviews,
                    &mut still_running,
                );
                section = "reviews";
            }
            "## Still Running" => {
                flush(
                    section,
                    &mut buffer,
                    &mut outcomes,
                    &mut reviews,
                    &mut still_running,
                );
                section = "running";
            }
            _ => buffer.push(line),
        }
    }
    flush(
        section,
        &mut buffer,
        &mut outcomes,
        &mut reviews,
        &mut still_running,
    );
    let complete = reviews.is_empty() && still_running.is_empty();
    Some(json!({
        "outcomes": outcomes,
        "reviews": reviews,
        "still_running": still_running,
        "complete": complete,
    }))
}

fn strip_join_trailer(text: &str) -> &str {
    const TRAILERS: [&str; 4] = [
        "Resolve each review ticket once (or cancel its child) before giving a final answer.",
        "All children finished; synthesize and conclude.",
        "Other children are still running and will wake you automatically; end turn if waiting.",
        "Resolve each ticket once (or cancel its child), or it may escalate automatically.",
    ];
    let trimmed = text.trim_end();
    for trailer in TRAILERS {
        if let Some(before) = trimmed.strip_suffix(trailer) {
            return before.trim_end();
        }
    }
    trimmed
}

fn parse_heading_target(line: &str) -> Option<(&str, Option<&str>, &str)> {
    let rest = line.strip_prefix("### `")?;
    let (handle, rest) = rest.split_once('`')?;
    let rest = rest.trim_start();
    let (label, rest) = if let Some(after_dash) = rest.strip_prefix("— ") {
        let (label, rest) = after_dash.rsplit_once(" (")?;
        (Some(label.trim()), rest)
    } else {
        (None, rest.strip_prefix('(')?)
    };
    let meta = rest.strip_suffix(')')?;
    Some((handle, label, meta))
}

fn parse_outcomes(lines: &[&str]) -> Vec<Value> {
    let mut entries: Vec<(Value, Vec<&str>)> = Vec::new();
    for &line in lines {
        if let Some((handle, label, meta)) = parse_heading_target(line) {
            let mut parts: Vec<&str> = meta.split(" · ").collect();
            let Some(&status) = parts.first() else {
                continue;
            };
            if matches!(status, "done" | "failed" | "cancelled") {
                parts.remove(0);
                let resumable = if parts.last() == Some(&"resumable") {
                    parts.pop();
                    true
                } else {
                    false
                };
                let (failure_kind, retry_in) = parts.last().map_or((None, None), |last| {
                    last.split_once(", retry in ")
                        .map_or((Some(*last), None), |(kind, time)| (Some(kind), Some(time)))
                });
                let failure_kind = failure_kind.filter(|token| {
                    matches!(
                        *token,
                        "cancelled"
                            | "timed_out"
                            | "context_full"
                            | "history_not_saved"
                            | "harness_lost"
                            | "start_refused"
                            | "sign_in_needed"
                            | "model_unavailable"
                            | "limit_reached"
                            | "failed"
                    )
                });
                if failure_kind.is_some() {
                    parts.pop();
                }
                let elapsed_ms = parts.pop().and_then(parse_duration_ms).unwrap_or(0);
                let candidate = (!parts.is_empty()).then(|| parts.join(" · "));
                let mut value = json!({
                    "handle": handle,
                    "label": label.unwrap_or(handle),
                    "status": status,
                    "elapsed_ms": elapsed_ms,
                    "resumable": resumable,
                });
                if let Some(candidate) = candidate {
                    value["candidate"] = Value::String(candidate);
                }
                if let Some(failure_kind) = failure_kind {
                    value["failure_kind"] = Value::String(failure_kind.to_owned());
                }
                if let Some(retry_in) = retry_in {
                    value["retry_in"] = Value::String(retry_in.to_owned());
                }
                entries.push((value, Vec::new()));
                continue;
            }
        }
        if let Some((_, body)) = entries.last_mut() {
            body.push(line);
        }
    }
    entries
        .into_iter()
        .map(|(mut value, body)| {
            let mut body = body.as_slice();
            if body
                .first()
                .is_some_and(|line| line.starts_with("Resume: "))
            {
                value["resume_instruction"] = Value::String(body[0].to_owned());
                body = &body[1..];
            }
            let report = body.join("\n").trim().to_owned();
            value["report"] = Value::String(report);
            value
        })
        .collect()
}

fn parse_duration_ms(token: &str) -> Option<u64> {
    if let Some(ms) = token.strip_suffix("ms") {
        return ms.parse::<u64>().ok();
    }
    let seconds = token.strip_suffix('s')?;
    if let Some((whole, frac)) = seconds.split_once('.') {
        let whole = whole.parse::<u64>().ok()?;
        let mut padded = frac.to_owned();
        while padded.len() < 3 {
            padded.push('0');
        }
        padded.truncate(3);
        let millis = padded.parse::<u64>().ok()?;
        Some(whole.saturating_mul(1_000).saturating_add(millis))
    } else {
        seconds.parse::<u64>().ok().map(|s| s.saturating_mul(1_000))
    }
}

fn parse_reviews(lines: &[&str]) -> Vec<Value> {
    let mut entries: Vec<(Value, Vec<&str>)> = Vec::new();
    for &line in lines {
        if let Some((ticket, None, meta)) = parse_heading_target(line)
            && let Some((kind, rev)) = meta.split_once(" · rev ")
            && matches!(kind, "permission" | "question")
            && let Ok(revision) = rev.parse::<u64>()
        {
            entries.push((
                json!({
                    "ticket": ticket,
                    "kind": kind,
                    "revision": revision,
                }),
                Vec::new(),
            ));
            continue;
        }
        if let Some((_, body)) = entries.last_mut() {
            body.push(line);
        }
    }
    entries
        .into_iter()
        .map(|(mut value, body)| {
            let mut rest_start = body.len();
            for (index, line) in body.iter().enumerate() {
                if let Some(worker) = line.strip_prefix("- Worker: `") {
                    if let Some((handle, rest)) = worker.split_once('`') {
                        value["handle"] = Value::String(handle.to_owned());
                        let label = rest.trim_start().strip_prefix("— ").unwrap_or(handle);
                        value["label"] = Value::String(label.to_owned());
                    }
                } else if let Some(actor) = line.strip_prefix("- Actor: ") {
                    value["actor"] = Value::String(actor.to_owned());
                } else if let Some(title) = line.strip_prefix("- Title: ") {
                    value["title"] = Value::String(title.to_owned());
                } else if let Some(decisions) = line.strip_prefix("- Allowed decisions: ") {
                    let list: Vec<Value> = decisions
                        .split(", ")
                        .map(|item| Value::String(item.trim_matches('`').to_owned()))
                        .collect();
                    value["allowed_decisions"] = Value::Array(list);
                    rest_start = index + 1;
                    break;
                }
            }
            let rest = body[rest_start..].join("\n");
            let (detail, schema) =
                if let Some((before, after)) = rest.split_once("Answer schema:\n```json\n") {
                    let schema = after
                        .split_once("\n```")
                        .and_then(|(json_text, _)| serde_json::from_str::<Value>(json_text).ok());
                    (before.trim().to_owned(), schema)
                } else {
                    (rest.trim().to_owned(), None)
                };
            value["detail"] = Value::String(detail);
            if let Some(schema) = schema {
                value["answer_schema"] = schema;
            }
            value
        })
        .collect()
}

fn parse_running(lines: &[&str]) -> Vec<Value> {
    lines
        .iter()
        .filter_map(|line| {
            let rest = line.strip_prefix("- `")?;
            let (handle, rest) = rest.split_once('`')?;
            let rest = rest.trim_start();
            let (label, rest) = if let Some(after_dash) = rest.strip_prefix("— ") {
                let (label, rest) = after_dash.rsplit_once(" (")?;
                (label.trim(), rest)
            } else {
                (handle, rest.strip_prefix('(')?)
            };
            let meta = rest.strip_suffix(')')?;
            let mut parts = meta.splitn(2, " · ");
            let state = parts.next()?;
            let mut value = json!({
                "handle": handle,
                "label": label,
                "state": state,
            });
            if let Some(candidate) = parts.next() {
                value["candidate"] = Value::String(candidate.to_owned());
            }
            Some(value)
        })
        .collect()
}

fn list<'a>(update: &'a Value, name: &str) -> &'a [Value] {
    update[name].as_array().map_or(&[], Vec::as_slice)
}

pub(crate) fn keep_early_outcomes(shared: &Shared, prompt_text: &str) -> bool {
    let Some(update) = extract_subagent_update(prompt_text) else {
        return false;
    };
    if list(&update, "still_running").is_empty() || !list(&update, "reviews").is_empty() {
        return false;
    }
    shared
        .early_outcomes
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .extend_from_slice(list(&update, "outcomes"));
    shared.early_updates.fetch_add(1, Ordering::SeqCst);
    true
}

pub(crate) fn with_early_outcomes(shared: &Shared, mut update: Value) -> Value {
    let early = shared
        .early_outcomes
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    if !early.is_empty() {
        update["outcomes"] = early
            .iter()
            .chain(list(&update, "outcomes"))
            .cloned()
            .collect();
    }
    update
}

pub(crate) fn forget_early_outcomes(shared: &Shared) {
    shared
        .early_outcomes
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .clear();
}
