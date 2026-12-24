use crate::orchestration::child::ChildSession;
use crate::orchestration::projection::ProjectionMeta;

pub(crate) fn child_meta(child: &ChildSession) -> ProjectionMeta {
    ProjectionMeta::child(
        &child.parent_scope,
        child.tier,
        &child.worker_name,
        child.spawn_seq,
    )
    .with_execution(
        &child.harness_id,
        child.model_id.as_deref(),
        child.effort.as_deref(),
    )
    .with_native_session(child.native_session_id())
}

pub(crate) fn normalize_worker(requested: &str) -> String {
    let mut normalized = String::new();
    let mut last_dash = false;
    for character in requested.trim().chars() {
        let character = if character.is_whitespace() || character == '_' {
            '-'
        } else {
            character
        };
        if character.is_ascii_alphanumeric() {
            normalized.extend(character.to_lowercase());
            last_dash = false;
        } else if character == '-' && !last_dash && !normalized.is_empty() {
            normalized.push('-');
            last_dash = true;
        }
    }
    while normalized.ends_with('-') {
        normalized.pop();
    }
    if normalized.is_empty() {
        return "worker".to_owned();
    }
    let mut normalized = normalized.chars().take(32).collect::<String>();
    while normalized.ends_with('-') {
        normalized.pop();
    }
    if normalized.is_empty() {
        "worker".to_owned()
    } else {
        normalized
    }
}
