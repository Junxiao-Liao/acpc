use std::time::Duration;

use acpc_protocol::rpc::RpcError;
use serde_json::Value;

use super::DriverError;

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
const QUOTA_IS_USED_UP: [&str; 13] = [
    "insufficient_quota",
    "insufficient quota",
    "insufficient_credit",
    "insufficient credit",
    "insufficient balance",
    "credit balance",
    "out of credits",
    "payment required",
    "exceeded your current quota",
    "usage limit",
    "billing_error",
    "per-day",
    "per day",
];
const TOO_MANY_REQUESTS: [&str; 8] = [
    "rate limit",
    "rate_limit",
    "rate-limit",
    "ratelimit",
    "too many requests",
    "per-min",
    "per minute",
    "per min",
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

pub(crate) fn classify_rpc_error(error: &RpcError, detail: String) -> DriverError {
    let message = error.message.to_lowercase();
    let asks_for_login = error.code == AUTHENTICATION_REQUIRED && says(&message, &LOGIN_WORDS);
    let data = error.data.as_ref();
    let text = data.map_or_else(
        || message.clone(),
        |data| format!("{message} {}", data.to_string().to_lowercase()),
    );
    let status = http_status(error.code)
        .or_else(|| {
            let data = data?;
            field(data, status_field, DEEPEST_ERROR_FIELD)
        })
        .or_else(|| status_in(&text));
    let retry_after = data
        .and_then(|data| field(data, retry_field, DEEPEST_ERROR_FIELD))
        .or_else(|| wait_in(&text));
    match failure_named_in(&text, status, retry_after, detail) {
        DriverError::Transient(detail) if asks_for_login => DriverError::LoginRequired(detail),
        failure => failure,
    }
}

pub(crate) fn classify_stop_or_notice(stop_reason: Option<&str>, notice: &str) -> DriverError {
    let text = format!("{} {notice}", stop_reason.unwrap_or_default()).to_lowercase();
    failure_named_in(&text, status_in(&text), wait_in(&text), notice.to_owned())
}

fn failure_named_in(
    text: &str,
    status: Option<u16>,
    retry_after: Option<Duration>,
    detail: String,
) -> DriverError {
    if says(text, &CONTEXT_IS_FULL) {
        DriverError::ContextLengthExceeded(detail)
    } else if status == Some(402) || says(text, &QUOTA_IS_USED_UP) {
        DriverError::QuotaOrCreditExhausted(detail)
    } else if status == Some(429) || says(text, &TOO_MANY_REQUESTS) {
        DriverError::RateLimited {
            retry_after,
            detail,
        }
    } else if text.contains("billing") {
        DriverError::QuotaOrCreditExhausted(detail)
    } else if says(text, &MODEL_IS_UNKNOWN) || (status == Some(404) && text.contains("model")) {
        DriverError::ModelNotFound(detail)
    } else if matches!(status, Some(401 | 403)) || says(text, &LOGIN_IS_NEEDED) {
        DriverError::LoginRequired(detail)
    } else {
        DriverError::Transient(detail)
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
