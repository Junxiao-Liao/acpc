use crate::orchestration::control::WorkerInvocation;
use crate::prompts;

const FENCE: &str = "```acpc-delegate";
const UNREADABLE_IN_A_ROW: usize = 3;

pub(crate) enum FallbackDirective {
    None,
    Delegate(Vec<WorkerInvocation>),
    Error(String),
}

#[derive(Default)]
pub(crate) struct UnreadableDelegations {
    in_a_row: usize,
}

impl UnreadableDelegations {
    pub(crate) fn answer_to(&mut self, directive: FallbackDirective) -> FallbackDirective {
        if !matches!(directive, FallbackDirective::Error(_)) {
            self.in_a_row = 0;
            return directive;
        }
        self.in_a_row += 1;
        if self.in_a_row == UNREADABLE_IN_A_ROW {
            FallbackDirective::None
        } else {
            directive
        }
    }
}

pub(crate) fn parse_fallback(text: &str) -> FallbackDirective {
    let Some(start) = text.find(FENCE) else {
        return FallbackDirective::None;
    };
    let payload_start = start + FENCE.len();
    let remainder = &text[payload_start..];
    if !remainder.starts_with('\n') && !remainder.starts_with("\r\n") {
        return FallbackDirective::Error(
            "invalid acpc-delegate block: opening fence is malformed".to_owned(),
        );
    }
    let Some(end) = remainder.find("```") else {
        return FallbackDirective::Error(
            "invalid acpc-delegate block: closing fence is missing".to_owned(),
        );
    };
    let payload = remainder[..end].trim();
    if payload.is_empty() {
        return FallbackDirective::Error(
            "invalid acpc-delegate block: JSON payload is empty".to_owned(),
        );
    }
    if remainder[end + 3..].find(FENCE).is_some() {
        return FallbackDirective::Error(
            "invalid acpc-delegate response: use at most one delegation block".to_owned(),
        );
    }
    match acpc_protocol::orchestration::parse_fallback_operations(payload) {
        Ok(operations) => FallbackDirective::Delegate(
            operations.into_iter().map(WorkerInvocation::from).collect(),
        ),
        Err(error) => FallbackDirective::Error(format!("invalid acpc-delegate block: {error}")),
    }
}

pub(crate) fn text_beside_operations(text: &str) -> String {
    let (before, rest) = text.split_once(FENCE).unwrap_or((text, ""));
    let after = rest.split_once("```").map_or("", |(_, after)| after);
    format!("{before}{after}")
}

pub(crate) fn error_prompt(error: &str) -> anyhow::Result<String> {
    prompts::render(
        "delegation/fallback_error.md",
        prompts::FALLBACK_ERROR,
        &[("error", error)],
    )
}

pub(crate) fn results_prompt(results: &[(String, String, bool)]) -> anyhow::Result<String> {
    let rows = results
        .iter()
        .map(|(label, text, ok)| {
            let result = serde_json::from_str::<serde_json::Value>(text)
                .unwrap_or_else(|_| serde_json::Value::String(text.clone()));
            if *ok {
                serde_json::json!({"operation":label,"ok":true,"result":result})
            } else {
                serde_json::json!({"operation":label,"ok":false,"error":text})
            }
        })
        .collect::<Vec<_>>();
    prompts::render(
        "delegation/fallback_results.md",
        prompts::FALLBACK_RESULTS,
        &[("payload", &serde_json::to_string(&rows)?)],
    )
}
