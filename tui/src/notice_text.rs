use rust_i18n::t;
use serde_json::Value;

use crate::strings::cli;

pub(crate) fn notice_text(update: &Value) -> Option<String> {
    let trimmed_text = |field: &str| {
        update
            .get(field)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
    };
    if trimmed_text("severity") == Some("info") {
        return None;
    }
    match (trimmed_text("title"), trimmed_text("description")) {
        (Some(title), Some(description)) => Some(
            t!(
                cli::NOTICE_WITH_DETAIL,
                title = title,
                description = description
            )
            .into_owned(),
        ),
        (Some(title), None) => Some(title.to_owned()),
        (None, _) => trimmed_text("message").map(str::to_owned),
    }
}

pub(crate) fn notice_of_update(update: &Value) -> Option<String> {
    match update.get("sessionUpdate").and_then(Value::as_str)? {
        "notice" | "session_notice" => notice_text(update),
        _ => None,
    }
}
