use std::time::{Duration, SystemTime};

use acpc_protocol::orchestration::FailureKind;
use acpc_protocol::rpc::RpcError;
use serde_json::Value;

use super::Failure;

const AUTHENTICATION_REQUIRED: i64 = -32000;
const DEEPEST_ERROR_FIELD: usize = 4;
const LONGEST_RETRY_AFTER: Duration = Duration::from_hours(24);

const CONTEXT_IS_FULL: [&str; 10] = [
    "context_length_exceeded",
    "context_window_exceeded",
    "context length",
    "context window",
    "maximum context",
    "context limit",
    "prompt is too long",
    "prompt too long",
    "prompt_too_long",
    "input is too long",
];
const LIMIT_IS_REACHED: [&str; 21] = [
    "rate limit",
    "rate_limit",
    "rate-limit",
    "ratelimit",
    "too many requests",
    "usage limit",
    "per-min",
    "per minute",
    "per min",
    "per-day",
    "per day",
    "insufficient_quota",
    "insufficient quota",
    "exceeded your current quota",
    "insufficient_credit",
    "insufficient credit",
    "insufficient balance",
    "credit balance",
    "out of credits",
    "payment required",
    "billing",
];
const MODEL_IS_UNKNOWN: [&str; 6] = [
    "model not found",
    "model_not_found",
    "unknown model",
    "no such model",
    "model does not exist",
    "model is not supported",
];
const LOGIN_IS_NEEDED: [&str; 10] = [
    "authentication required",
    "authentication_error",
    "authentication failed",
    "unauthorized",
    "not logged in",
    "please log in",
    "please login",
    "login required",
    "invalid api key",
    "invalid_api_key",
];
const LOGIN_WORDS: [&str; 4] = ["auth", "login", "log in", "sign in"];
const WORDS_BEFORE_A_STATUS: [&str; 5] = ["http", "status", "code", "error", "statuscode"];
const WORDS_BEFORE_A_WAIT: [&str; 7] = [
    "retry after",
    "retry-after",
    "try again in",
    "retry in",
    "retrying in",
    "next try in",
    "resets in",
];

pub(crate) fn failure_in_answer(error: &RpcError, detail: String) -> Failure {
    let message = error.message.to_lowercase();
    let data = error.data.as_ref();
    let text = data.map_or_else(
        || message.clone(),
        |data| format!("{message} {}", data.to_string().to_lowercase()),
    );
    if let Some(wait) = data.and_then(|data| field(data, retry_field, DEEPEST_ERROR_FIELD)) {
        return limit_reached(Some(wait), detail);
    }
    let status = http_status(error.code)
        .or_else(|| {
            let data = data?;
            field(data, status_field, DEEPEST_ERROR_FIELD)
        })
        .or_else(|| status_in(&text));
    let asks_for_login = error.code == AUTHENTICATION_REQUIRED && says(&message, &LOGIN_WORDS);
    match failure_named_in(&text, status, detail) {
        failure if failure.kind == FailureKind::Failed && asks_for_login => Failure {
            kind: FailureKind::SignInNeeded,
            ..failure
        },
        failure => failure,
    }
}

pub(crate) fn failure_in_notice(stop_reason: Option<&str>, notice: &str) -> Failure {
    let text = format!("{} {notice}", stop_reason.unwrap_or_default()).to_lowercase();
    failure_named_in(&text, status_in(&text), notice.to_owned())
}

fn failure_named_in(text: &str, status: Option<u16>, detail: String) -> Failure {
    let kind = match status {
        Some(402 | 429) => FailureKind::LimitReached,
        Some(401) => FailureKind::SignInNeeded,
        _ if says(text, &CONTEXT_IS_FULL) => FailureKind::ContextFull,
        _ if says(text, &LIMIT_IS_REACHED) => FailureKind::LimitReached,
        Some(404) if text.contains("model") => FailureKind::ModelUnavailable,
        _ if says(text, &MODEL_IS_UNKNOWN) => FailureKind::ModelUnavailable,
        Some(403) => FailureKind::SignInNeeded,
        _ if says(text, &LOGIN_IS_NEEDED) => FailureKind::SignInNeeded,
        _ => FailureKind::Failed,
    };
    if kind == FailureKind::LimitReached {
        limit_reached(wait_in(text), detail)
    } else {
        Failure::new(kind, detail)
    }
}

fn limit_reached(wait: Option<Duration>, detail: String) -> Failure {
    Failure {
        retry_at: wait.map(|wait| SystemTime::now() + wait),
        ..Failure::new(FailureKind::LimitReached, detail)
    }
}

fn says(text: &str, phrases: &[&str]) -> bool {
    phrases.iter().any(|phrase| text.contains(phrase))
}

fn http_status(number: i64) -> Option<u16> {
    u16::try_from(number)
        .ok()
        .filter(|number| (400..600).contains(number))
}

fn status_in(text: &str) -> Option<u16> {
    let words: Vec<&str> = text
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    words.windows(2).find_map(|pair| match pair {
        [before, number] if WORDS_BEFORE_A_STATUS.contains(before) => {
            number.parse().ok().and_then(http_status)
        }
        _ => None,
    })
}

fn field<T>(value: &Value, read: fn(&str, &Value) -> Option<T>, depth: usize) -> Option<T> {
    let deeper = depth.checked_sub(1)?;
    match value {
        Value::Object(fields) => fields
            .iter()
            .find_map(|(name, value)| read(&plain_name(name), value))
            .or_else(|| fields.values().find_map(|value| field(value, read, deeper))),
        Value::Array(items) => items.iter().find_map(|item| field(item, read, deeper)),
        _ => None,
    }
}

fn plain_name(name: &str) -> String {
    name.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_lowercase()
}

fn status_field(name: &str, value: &Value) -> Option<u16> {
    let number = value.as_i64().filter(|_| {
        matches!(
            name,
            "status" | "statuscode" | "httpstatus" | "httpstatuscode" | "code"
        )
    })?;
    http_status(number)
}

fn retry_field(name: &str, value: &Value) -> Option<Duration> {
    let text = value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_lowercase);
    match name {
        "retryafterms" => wait_at_the_start(&format!("{text}ms")),
        "retryafter" | "retryafterseconds" | "retrydelay" => wait_at_the_start(&text),
        _ => None,
    }
}

fn wait_in(text: &str) -> Option<Duration> {
    WORDS_BEFORE_A_WAIT.iter().find_map(|words| {
        let (_, after) = text.split_once(words)?;
        wait_at_the_start(after.trim_start_matches([' ', ':', '=', '"']))
    })
}

fn wait_at_the_start(text: &str) -> Option<Duration> {
    let mut rest = text;
    let mut wait = None;
    loop {
        rest = rest.trim_start();
        let end = rest
            .find(|character: char| !character.is_ascii_digit() && character != '.')
            .unwrap_or(rest.len());
        let (number, after) = rest.split_at(end);
        let Ok(number) = number.parse::<f64>() else {
            return wait;
        };
        let after = after.trim_start();
        let end = after
            .find(|character: char| !character.is_ascii_alphabetic())
            .unwrap_or(after.len());
        let (unit, after) = after.split_at(end);
        let seconds = match unit {
            "ms" | "millisecond" | "milliseconds" => number / 1000.0,
            "m" | "min" | "mins" | "minute" | "minutes" => number * 60.0,
            "h" | "hour" | "hours" => number * 3600.0,
            _ => number,
        };
        let part = Duration::try_from_secs_f64(seconds).ok()?;
        wait = Some(
            wait.unwrap_or(Duration::ZERO)
                .saturating_add(part)
                .min(LONGEST_RETRY_AFTER),
        );
        rest = after;
    }
}
