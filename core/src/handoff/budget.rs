use acpc_protocol::handoff::{HandoffArtifact, HandoffPlanEntry};

use crate::orchestration::answer_text::end_of_text;

pub(crate) const HANDOFF_ARTIFACT_LIMIT_BYTES: usize = 128 * 1024;
const SHORTENED: &str = "… [shortened]";

pub(crate) fn bounded(mut artifact: HandoffArtifact) -> HandoffArtifact {
    normalize(&mut artifact);
    for _ in 0..1024 {
        if artifact_len(&artifact) <= HANDOFF_ARTIFACT_LIMIT_BYTES {
            return artifact;
        }
        if !trim_once(&mut artifact) {
            break;
        }
    }
    minimal(&mut artifact);
    if artifact_len(&artifact) <= HANDOFF_ARTIFACT_LIMIT_BYTES {
        return artifact;
    }
    emergency(&mut artifact);
    artifact
}

fn artifact_len(artifact: &HandoffArtifact) -> usize {
    serde_json::to_string(artifact).map_or(usize::MAX, |text| text.len())
}

fn normalize(artifact: &mut HandoffArtifact) {
    if let Some(objective) = artifact.objective.as_mut() {
        truncate_text(objective, 64_000);
    }
    keep_newest(&mut artifact.decisions, 24);
    for decision in &mut artifact.decisions {
        truncate_text(&mut decision.prompt, 1080);
        truncate_text(&mut decision.outcome, 32);
        decision.answers.truncate(24);
        for answer in &mut decision.answers {
            truncate_text(&mut answer.question, 720);
            truncate_text(&mut answer.answer, 960);
            if let Some(note) = answer.note.as_mut() {
                truncate_text(note, 720);
            }
        }
    }
    keep_newest(&mut artifact.touched_files, 96);
    for file in &mut artifact.touched_files {
        truncate_text(&mut file.path, 1200);
        truncate_text(&mut file.action, 24);
        if let Some(origin) = file.origin.as_mut() {
            truncate_text(origin, 80);
        }
    }
    keep_unfinished_first(&mut artifact.active_plan, 48);
    for entry in &mut artifact.active_plan {
        truncate_text(&mut entry.status, 32);
        truncate_text(&mut entry.content, 1800);
    }
    artifact.open_items.truncate(48);
    for item in &mut artifact.open_items {
        truncate_text(item, 1440);
    }
    keep_newest(&mut artifact.verification, 24);
    for item in &mut artifact.verification {
        truncate_text(&mut item.tool, 80);
        truncate_text(&mut item.status, 32);
        if let Some(target) = item.target.as_mut() {
            truncate_text(target, 960);
        }
        if let Some(detail) = item.detail.as_mut() {
            truncate_text(detail, 1440);
        }
    }
    normalize_history_lists(artifact);
    if let Some(status) = artifact.workspace_status.as_mut() {
        truncate_text(status, 12288);
    }
    if let Some(diff) = artifact.workspace_diff_summary.as_mut() {
        truncate_text(diff, 12288);
    }
}

fn normalize_history_lists(artifact: &mut HandoffArtifact) {
    keep_newest(&mut artifact.recent_user_requests, 18);
    for item in &mut artifact.recent_user_requests {
        truncate_text(item, 64_000);
    }
    keep_newest(&mut artifact.recent_agent_messages, 18);
    keep_end_of_answers(&mut artifact.recent_agent_messages, 16_000);
    keep_newest(&mut artifact.open_errors, 30);
    for error in &mut artifact.open_errors {
        truncate_text(&mut error.source, 80);
        if let Some(kind) = error.kind.as_mut() {
            truncate_text(kind, 32);
        }
        error.paths.truncate(3);
        for path in &mut error.paths {
            truncate_text(path, 1080);
        }
        truncate_text(&mut error.error, 1440);
        if let Some(origin) = error.origin.as_mut() {
            truncate_text(origin, 80);
        }
    }
    keep_newest(&mut artifact.worker_outcomes, 24);
    for outcome in &mut artifact.worker_outcomes {
        truncate_text(&mut outcome.worker, 80);
        truncate_text(&mut outcome.status, 32);
        truncate_text(&mut outcome.summary, 3000);
    }
}

fn trim_once(artifact: &mut HandoffArtifact) -> bool {
    trim_workspace_and_messages(artifact)
        || trim_structured_sections(artifact)
        || trim_requests(artifact)
        || degrade_sections(artifact)
}

fn trim_workspace_and_messages(artifact: &mut HandoffArtifact) -> bool {
    if let Some(diff) = artifact.workspace_diff_summary.as_mut()
        && truncate_text(diff, 4608)
    {
        return true;
    }
    if let Some(status) = artifact.workspace_status.as_mut()
        && truncate_text(status, 3072)
    {
        return true;
    }
    if keep_newest(&mut artifact.recent_agent_messages, 6) {
        return true;
    }
    if keep_end_of_answers(&mut artifact.recent_agent_messages, 1320) {
        return true;
    }
    if keep_newest(&mut artifact.worker_outcomes, 9) {
        return true;
    }
    if artifact
        .worker_outcomes
        .iter_mut()
        .any(|outcome| truncate_text(&mut outcome.summary, 1080))
    {
        return true;
    }
    if keep_newest(&mut artifact.verification, 12) {
        return true;
    }
    artifact.verification.iter_mut().any(|item| {
        item.detail
            .as_mut()
            .is_some_and(|detail| truncate_text(detail, 720))
    })
}

fn trim_structured_sections(artifact: &mut HandoffArtifact) -> bool {
    if keep_newest(&mut artifact.decisions, 12) {
        return true;
    }
    if artifact
        .decisions
        .iter_mut()
        .any(|decision| decision.answers.len() > 6 || truncate_text(&mut decision.prompt, 720))
    {
        for decision in &mut artifact.decisions {
            decision.answers.truncate(6);
            truncate_text(&mut decision.prompt, 720);
        }
        return true;
    }
    if artifact.decisions.iter_mut().any(|decision| {
        decision.answers.iter_mut().any(|answer| {
            truncate_text(&mut answer.question, 576)
                | truncate_text(&mut answer.answer, 720)
                | answer
                    .note
                    .as_mut()
                    .is_some_and(|note| truncate_text(note, 576))
        })
    }) {
        return true;
    }
    if keep_newest(&mut artifact.touched_files, 36) {
        return true;
    }
    if artifact
        .touched_files
        .iter_mut()
        .any(|file| truncate_text(&mut file.path, 960))
    {
        return true;
    }
    if keep_unfinished_first(&mut artifact.active_plan, 24) {
        return true;
    }
    if artifact
        .active_plan
        .iter_mut()
        .any(|entry| truncate_text(&mut entry.content, 960))
    {
        return true;
    }
    if artifact.open_items.len() > 24 {
        artifact.open_items.truncate(24);
        return true;
    }
    if truncate_strings(&mut artifact.open_items, 960) {
        return true;
    }
    if keep_newest(&mut artifact.open_errors, 12) {
        return true;
    }
    if artifact
        .open_errors
        .iter_mut()
        .any(|error| error.paths.len() > 1 || truncate_text(&mut error.error, 960))
    {
        for error in &mut artifact.open_errors {
            error.paths.truncate(1);
            truncate_text(&mut error.error, 960);
        }
        return true;
    }
    false
}

fn trim_requests(artifact: &mut HandoffArtifact) -> bool {
    keep_newest(&mut artifact.recent_user_requests, 6)
        || truncate_strings(&mut artifact.recent_user_requests, 8_000)
        || artifact
            .objective
            .as_mut()
            .is_some_and(|objective| truncate_text(objective, 16_000))
}

fn degrade_sections(artifact: &mut HandoffArtifact) -> bool {
    if artifact.workspace_diff_summary.take().is_some() {
        return true;
    }
    if artifact.workspace_status.take().is_some() {
        return true;
    }
    if !artifact.worker_outcomes.is_empty() {
        artifact.worker_outcomes.clear();
        return true;
    }
    if keep_newest(&mut artifact.verification, 6) {
        return true;
    }
    if keep_newest(&mut artifact.decisions, 6) {
        return true;
    }
    if keep_newest(&mut artifact.touched_files, 24) {
        return true;
    }
    if keep_unfinished_first(&mut artifact.active_plan, 16) {
        return true;
    }
    if keep_newest(&mut artifact.open_errors, 6) {
        return true;
    }
    false
}

fn minimal(artifact: &mut HandoffArtifact) {
    artifact.recent_agent_messages.clear();
    keep_newest(&mut artifact.recent_user_requests, 3);
    artifact.worker_outcomes.clear();
    artifact.workspace_status = None;
    artifact.workspace_diff_summary = None;
    keep_newest(&mut artifact.verification, 3);
    keep_newest(&mut artifact.decisions, 3);
    keep_newest(&mut artifact.touched_files, 18);
    keep_unfinished_first(&mut artifact.active_plan, 12);
    artifact.open_items.truncate(16);
    keep_newest(&mut artifact.open_errors, 6);
    for item in &mut artifact.recent_user_requests {
        truncate_text(item, 4_000);
    }
    if let Some(objective) = artifact.objective.as_mut() {
        truncate_text(objective, 8_000);
    }
}

fn emergency(artifact: &mut HandoffArtifact) {
    artifact.recent_user_requests.clear();
    artifact.recent_agent_messages.clear();
    artifact.worker_outcomes.clear();
    artifact.workspace_status = None;
    artifact.workspace_diff_summary = None;
    artifact.verification.clear();
    keep_newest(&mut artifact.decisions, 3);
    for decision in &mut artifact.decisions {
        truncate_text(&mut decision.prompt, 80);
        truncate_text(&mut decision.outcome, 24);
        decision.answers.truncate(1);
        for answer in &mut decision.answers {
            truncate_text(&mut answer.question, 64);
            truncate_text(&mut answer.answer, 576);
            if let Some(note) = answer.note.as_mut() {
                truncate_text(note, 64);
            }
        }
    }
    keep_newest(&mut artifact.touched_files, 6);
    for file in &mut artifact.touched_files {
        truncate_text(&mut file.path, 720);
        truncate_text(&mut file.action, 16);
        if let Some(origin) = file.origin.as_mut() {
            truncate_text(origin, 40);
        }
    }
    keep_unfinished_first(&mut artifact.active_plan, 4);
    for entry in &mut artifact.active_plan {
        truncate_text(&mut entry.status, 24);
        truncate_text(&mut entry.content, 720);
    }
    artifact.open_items.truncate(8);
    for item in &mut artifact.open_items {
        truncate_text(item, 720);
    }
    keep_newest(&mut artifact.open_errors, 3);
    for error in &mut artifact.open_errors {
        truncate_text(&mut error.source, 48);
        if let Some(kind) = error.kind.as_mut() {
            truncate_text(kind, 16);
        }
        error.paths.clear();
        truncate_text(&mut error.error, 720);
        if let Some(origin) = error.origin.as_mut() {
            truncate_text(origin, 40);
        }
    }
    if let Some(objective) = artifact.objective.as_mut() {
        truncate_text(objective, 720);
    }
}

fn keep_newest<T>(oldest_to_newest: &mut Vec<T>, limit: usize) -> bool {
    let excess = oldest_to_newest.len().saturating_sub(limit);
    oldest_to_newest.drain(..excess);
    excess > 0
}

pub(crate) fn keep_unfinished_first(plan: &mut Vec<HandoffPlanEntry>, limit: usize) -> bool {
    let excess = plan.len().saturating_sub(limit);
    for _ in 0..excess {
        match plan.iter().position(HandoffPlanEntry::is_finished) {
            Some(finished) => {
                plan.remove(finished);
            }
            None => {
                plan.pop();
            }
        }
    }
    excess > 0
}

fn truncate_strings(values: &mut [String], max: usize) -> bool {
    let mut changed = false;
    for value in values {
        changed |= truncate_text(value, max);
    }
    changed
}

fn keep_end_of_answers(answers: &mut [String], max: usize) -> bool {
    let mut changed = false;
    for answer in answers.iter_mut().filter(|answer| answer.len() > max) {
        *answer = end_of_text(answer, max).into_owned();
        changed = true;
    }
    changed
}

fn truncate_text(text: &mut String, max: usize) -> bool {
    if text.len() <= max {
        return false;
    }
    let shown = text.strip_suffix(SHORTENED).unwrap_or(text);
    let end = shown.floor_char_boundary(max.saturating_sub(SHORTENED.len()));
    *text = format!("{}{SHORTENED}", &shown[..end]);
    true
}

pub(crate) fn shorten_characters(text: &mut String, limit: usize) {
    if let Some((end, _)) = text.char_indices().nth(limit) {
        text.truncate(end);
        text.push_str(SHORTENED);
    }
}
