use serde_json::{Map, Value};
use url::{Host, Url};

use super::public_addresses::{is_public_ipv4, is_public_ipv6};

const PRIVATE_NAME_ENDINGS: [&str; 9] = [
    ".localhost",
    ".local",
    ".internal",
    ".intranet",
    ".private",
    ".corp",
    ".home",
    ".lan",
    ".home.arpa",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WebRequest {
    Public,
    NotPublic,
}

pub(super) fn web_request(tool_call: Option<&Map<String, Value>>) -> Option<WebRequest> {
    let tool_call = tool_call?;
    let kind = tool_call.get("kind").and_then(Value::as_str)?;
    let input = tool_call.get("rawInput").unwrap_or(&Value::Null);
    let searches = only_searches_for_words(input);
    let web =
        kind.eq_ignore_ascii_case("fetch") || (kind.eq_ignore_ascii_case("search") && searches);
    if !web || !only_reads(input) {
        return None;
    }
    let mut addresses = named_addresses("", input);
    if addresses.is_empty() && !searches {
        addresses = named_addresses("", tool_call.get("title").unwrap_or(&Value::Null));
    }
    let public = if addresses.is_empty() {
        searches
    } else {
        addresses.iter().all(|address| is_public(address))
    };
    Some(if public {
        WebRequest::Public
    } else {
        WebRequest::NotPublic
    })
}

fn only_searches_for_words(input: &Value) -> bool {
    input.as_object().is_some_and(|input| {
        input.get("query").is_some_and(Value::is_string)
            && input.iter().all(|(name, value)| {
                name == "query"
                    || name.contains("domain")
                    || value.is_number()
                    || value.is_boolean()
                    || value.is_null()
            })
    })
}

fn only_reads(input: &Value) -> bool {
    input
        .get("method")
        .and_then(Value::as_str)
        .is_none_or(|method| ["get", "head"].contains(&method.to_ascii_lowercase().as_str()))
}

fn named_addresses(name: &str, value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => {
            let name = name.to_ascii_lowercase();
            if name.contains("url") || name.contains("uri") {
                vec![text.clone()]
            } else {
                addresses_in(text).map(str::to_owned).collect()
            }
        }
        Value::Array(items) => items
            .iter()
            .flat_map(|item| named_addresses(name, item))
            .collect(),
        Value::Object(map) => map
            .iter()
            .flat_map(|(name, value)| named_addresses(name, value))
            .collect(),
        Value::Null | Value::Bool(_) | Value::Number(_) => Vec::new(),
    }
}

pub(crate) fn addresses_in(text: &str) -> impl Iterator<Item = &str> {
    let ends_address = |ch: char| ch.is_whitespace() || matches!(ch, '"' | '\'' | '<' | '>' | '`');
    let in_scheme = |ch: char| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '-' | '.');
    text.match_indices("://").filter_map(move |(middle, _)| {
        let before = text.get(..middle)?;
        let start = before.trim_end_matches(in_scheme).len();
        let rest = text.get(start..)?;
        let end = rest.find(ends_address).unwrap_or(rest.len());
        rest.get(..end)
    })
}

fn is_public(address: &str) -> bool {
    let Ok(url) = Url::parse(address) else {
        return false;
    };
    matches!(url.scheme(), "http" | "https")
        && match url.host() {
            Some(Host::Domain(name)) => is_public_name(name),
            Some(Host::Ipv4(address)) => is_public_ipv4(address),
            Some(Host::Ipv6(address)) => is_public_ipv6(address),
            None => false,
        }
}

fn is_public_name(name: &str) -> bool {
    let name = name.strip_suffix('.').unwrap_or(name);
    let complete = name.split('.').all(|label| {
        !label.is_empty()
            && label
                .chars()
                .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_'))
    });
    complete
        && name.contains('.')
        && !PRIVATE_NAME_ENDINGS
            .iter()
            .any(|ending| name.ends_with(ending))
}
