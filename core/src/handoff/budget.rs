use acpc_protocol::handoff::{HandoffArtifact, HandoffPlanEntry};

pub(crate) const HANDOFF_ARTIFACT_LIMIT_BYTES: usize = 16 * 1024;

pub(crate) fn bounded(mut artifact: HandoffArtifact) -> HandoffArtifact {
    normalize(&mut artifact);
    for _ in 0..256 {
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
        truncate_text(objective, 800);
    }
    keep_newest(&mut artifact.decisions, 8);
    for decision in &mut artifact.decisions {
        truncate_text(&mut decision.prompt, 180);
        truncate_text(&mut decision.outcome, 32);
        decision.answers.truncate(6);
        for answer in &mut decision.answers {
            truncate_text(&mut answer.question, 120);
            truncate_text(&mut answer.answer, 160);
            if let Some(note) = answer.note.as_mut() {
                truncate_text(note, 120);
            }
        }
    }
    keep_newest(&mut artifact.touched_files, 32);
    for file in &mut artifact.touched_files {
        truncate_text(&mut file.path, 200);
        truncate_text(&mut file.action, 24);
        if let Some(origin) = file.origin.as_mut() {
            truncate_text(origin, 80);
        }
    }
    keep_unfinished_first(&mut artifact.active_plan, 12);
    for entry in &mut artifact.active_plan {
        truncate_text(&mut entry.status, 32);
        truncate_text(&mut entry.content, 300);
    }
    artifact.open_items.truncate(12);
    for item in &mut artifact.open_items {
        truncate_text(item, 240);
    }
    keep_newest(&mut artifact.verification, 8);
    for item in &mut artifact.verification {
        truncate_text(&mut item.tool, 80);
        truncate_text(&mut item.status, 32);
        if let Some(target) = item.target.as_mut() {
            truncate_text(target, 160);
        }
        if let Some(detail) = item.detail.as_mut() {
            truncate_text(detail, 240);
        }
    }
    normalize_history_lists(artifact);
    if let Some(status) = artifact.workspace_status.as_mut() {
        truncate_text(status, 2048);
    }
    if let Some(diff) = artifact.workspace_diff_summary.as_mut() {
        truncate_text(diff, 2048);
    }
}

fn normalize_history_lists(artifact: &mut HandoffArtifact) {
    keep_newest(&mut artifact.recent_user_requests, 6);
    for item in &mut artifact.recent_user_requests {
        truncate_text(item, 700);
    }
    keep_newest(&mut artifact.recent_agent_messages, 6);
    for item in &mut artifact.recent_agent_messages {
        truncate_text(item, 700);
    }
    keep_newest(&mut artifact.open_errors, 10);
    for error in &mut artifact.open_errors {
        truncate_text(&mut error.source, 80);
        if let Some(kind) = error.kind.as_mut() {
            truncate_text(kind, 32);
        }
        error.paths.truncate(3);
        for path in &mut error.paths {
            truncate_text(path, 180);
        }
        truncate_text(&mut error.error, 240);
        if let Some(origin) = error.origin.as_mut() {
            truncate_text(origin, 80);
        }
    }
    keep_newest(&mut artifact.worker_outcomes, 8);
    for outcome in &mut artifact.worker_outcomes {
        truncate_text(&mut outcome.worker, 80);
        truncate_text(&mut outcome.status, 32);
        truncate_text(&mut outcome.summary, 500);
    }
}

fn trim_once(artifact: &mut HandoffArtifact) -> bool {
    trim_workspace_and_messages(artifact)
        || trim_structured_sections(artifact)
        || degrade_sections(artifact)
}

fn trim_workspace_and_messages(artifact: &mut HandoffArtifact) -> bool {
    if let Some(diff) = artifact.workspace_diff_summary.as_mut()
        && truncate_text(diff, 768)
    {
        return true;
    }
    if let Some(status) = artifact.workspace_status.as_mut()
        && truncate_text(status, 512)
    {
        return true;
    }
    if keep_newest(&mut artifact.recent_agent_messages, 2) {
        return true;
    }
    if truncate_strings(&mut artifact.recent_agent_messages, 220) {
        return true;
    }
    if keep_newest(&mut artifact.recent_user_requests, 2) {
        return true;
    }
    if truncate_strings(&mut artifact.recent_user_requests, 220) {
        return true;
    }
    if keep_newest(&mut artifact.worker_outcomes, 3) {
        return true;
    }
    if artifact
        .worker_outcomes
        .iter_mut()
        .any(|outcome| truncate_text(&mut outcome.summary, 180))
    {
        return true;
    }
    if keep_newest(&mut artifact.verification, 4) {
        return true;
    }
    artifact.verification.iter_mut().any(|item| {
        item.detail
            .as_mut()
            .is_some_and(|detail| truncate_text(detail, 120))
    })
}

fn trim_structured_sections(artifact: &mut HandoffArtifact) -> bool {
    if keep_newest(&mut artifact.decisions, 4) {
        return true;
    }
    if artifact
        .decisions
        .iter_mut()
        .any(|decision| decision.answers.len() > 3 || truncate_text(&mut decision.prompt, 120))
    {
        for decision in &mut artifact.decisions {
            decision.answers.truncate(3);
            truncate_text(&mut decision.prompt, 120);
        }
        return true;
    }
    if artifact.decisions.iter_mut().any(|decision| {
        decision.answers.iter_mut().any(|answer| {
            truncate_text(&mut answer.question, 96)
                | truncate_text(&mut answer.answer, 120)
                | answer
                    .note
                    .as_mut()
                    .is_some_and(|note| truncate_text(note, 96))
        })
    }) {
        return true;
    }
    if keep_newest(&mut artifact.touched_files, 12) {
        return true;
    }
    if artifact
        .touched_files
        .iter_mut()
        .any(|file| truncate_text(&mut file.path, 160))
    {
        return true;
    }
    if keep_unfinished_first(&mut artifact.active_plan, 6) {
        return true;
    }
    if artifact
        .active_plan
        .iter_mut()
        .any(|entry| truncate_text(&mut entry.content, 160))
    {
        return true;
    }
    if artifact.open_items.len() > 6 {
        artifact.open_items.truncate(6);
        return true;
    }
    if truncate_strings(&mut artifact.open_items, 160) {
        return true;
    }
    if keep_newest(&mut artifact.open_errors, 4) {
        return true;
    }
    if artifact
        .open_errors
        .iter_mut()
        .any(|error| error.paths.len() > 1 || truncate_text(&mut error.error, 160))
    {
        for error in &mut artifact.open_errors {
            error.paths.truncate(1);
            truncate_text(&mut error.error, 160);
        }
        return true;
    }
    artifact
        .objective
        .as_mut()
        .is_some_and(|objective| truncate_text(objective, 320))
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
    if keep_newest(&mut artifact.verification, 2) {
        return true;
    }
    if keep_newest(&mut artifact.decisions, 2) {
        return true;
    }
    if keep_newest(&mut artifact.touched_files, 8) {
        return true;
    }
    if keep_unfinished_first(&mut artifact.active_plan, 4) {
        return true;
    }
    if keep_newest(&mut artifact.open_errors, 2) {
        return true;
    }
    false
}

fn minimal(artifact: &mut HandoffArtifact) {
    artifact.recent_agent_messages.clear();
    keep_newest(&mut artifact.recent_user_requests, 1);
    artifact.worker_outcomes.clear();
    artifact.workspace_status = None;
    artifact.workspace_diff_summary = None;
    keep_newest(&mut artifact.verification, 1);
    keep_newest(&mut artifact.decisions, 1);
    keep_newest(&mut artifact.touched_files, 6);
    keep_unfinished_first(&mut artifact.active_plan, 3);
    artifact.open_items.truncate(4);
    keep_newest(&mut artifact.open_errors, 2);
    for item in &mut artifact.recent_user_requests {
        truncate_text(item, 160);
    }
    if let Some(objective) = artifact.objective.as_mut() {
        truncate_text(objective, 240);
    }
}

fn emergency(artifact: &mut HandoffArtifact) {
    artifact.recent_user_requests.clear();
    artifact.recent_agent_messages.clear();
    artifact.worker_outcomes.clear();
    artifact.workspace_status = None;
    artifact.workspace_diff_summary = None;
    artifact.verification.clear();
    keep_newest(&mut artifact.decisions, 1);
    for decision in &mut artifact.decisions {
        truncate_text(&mut decision.prompt, 80);
        truncate_text(&mut decision.outcome, 24);
        decision.answers.truncate(1);
        for answer in &mut decision.answers {
            truncate_text(&mut answer.question, 64);
            truncate_text(&mut answer.answer, 96);
            if let Some(note) = answer.note.as_mut() {
                truncate_text(note, 64);
            }
        }
    }
    keep_newest(&mut artifact.touched_files, 2);
    for file in &mut artifact.touched_files {
        truncate_text(&mut file.path, 120);
        truncate_text(&mut file.action, 16);
        if let Some(origin) = file.origin.as_mut() {
            truncate_text(origin, 40);
        }
    }
    keep_unfinished_first(&mut artifact.active_plan, 1);
    for entry in &mut artifact.active_plan {
        truncate_text(&mut entry.status, 24);
        truncate_text(&mut entry.content, 120);
    }
    artifact.open_items.truncate(2);
    for item in &mut artifact.open_items {
        truncate_text(item, 120);
    }
    keep_newest(&mut artifact.open_errors, 1);
    for error in &mut artifact.open_errors {
        truncate_text(&mut error.source, 48);
        if let Some(kind) = error.kind.as_mut() {
            truncate_text(kind, 16);
        }
        error.paths.clear();
        truncate_text(&mut error.error, 120);
        if let Some(origin) = error.origin.as_mut() {
            truncate_text(origin, 40);
        }
    }
    if let Some(objective) = artifact.objective.as_mut() {
        truncate_text(objective, 120);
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

fn truncate_text(text: &mut String, max: usize) -> bool {
    if text.len() <= max {
        return false;
    }
    let mut end = max;
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    true
}
