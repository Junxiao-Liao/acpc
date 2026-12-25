use std::net::{Ipv4Addr, Ipv6Addr};

use serde_json::{Map, Value};
use url::{Host, Url};

const PRIVATE_NAME_ENDINGS: [&str; 3] = [".localhost", ".local", ".internal"];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WebRequest {
    Public,
    NotPublic,
}

pub(super) fn web_request(tool_call: Option<&Map<String, Value>>) -> Option<WebRequest> {
    let tool_call = tool_call?;
    let kind = tool_call.get("kind").and_then(Value::as_str)?;
    let input = tool_call.get("rawInput").unwrap_or(&Value::Null);
    let fetches = kind.eq_ignore_ascii_case("fetch");
    let searches = kind.eq_ignore_ascii_case("search")
        && input.get("path").is_none()
        && input.get("pattern").is_none();
    if !fetches && !searches {
        return None;
    }
    let title = tool_call.get("title").unwrap_or(&Value::Null);
    let mut addresses = named_addresses("", input);
    if addresses.is_empty() {
        addresses = named_addresses("", title);
    }
    if !addresses.is_empty() {
        let public = addresses.iter().all(|address| is_public(address));
        return Some(if public {
            WebRequest::Public
        } else {
            WebRequest::NotPublic
        });
    }
    if searches && input.get("query").is_some_and(Value::is_string) {
        return Some(WebRequest::Public);
    }
    fetches.then_some(WebRequest::NotPublic)
}

fn named_addresses(name: &str, value: &Value) -> Vec<String> {
    match value {
        Value::String(text) => {
            let found: Vec<String> = addresses_in(text).map(str::to_owned).collect();
            let name = name.to_ascii_lowercase();
            if found.is_empty() && (name.contains("url") || name.contains("uri")) {
                vec![text.clone()]
            } else {
                found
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
    let name = name.trim_end_matches('.').to_ascii_lowercase();
    name.contains('.')
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '-' | '.' | '_'))
        && !PRIVATE_NAME_ENDINGS
            .iter()
            .any(|ending| name.ends_with(ending))
}

fn is_public_ipv4(address: Ipv4Addr) -> bool {
    let [first, second, third, _] = address.octets();
    let reserved = matches!(
        (first, second, third),
        (0 | 240..=255, _, _) | (100, 64..=127, _) | (192, 0, 0) | (198, 18 | 19, _)
    );
    !(reserved
        || address.is_private()
        || address.is_loopback()
        || address.is_link_local()
        || address.is_multicast()
        || address.is_documentation())
}

fn is_public_ipv6(address: Ipv6Addr) -> bool {
    let [first, second, ..] = address.segments();
    let global_unicast = first & 0xe000 == 0x2000;
    let carries_another_address = first == 0x2002 || (first == 0x2001 && second == 0);
    let documentation = first == 0x2001 && second == 0x0db8;
    global_unicast && !carries_another_address && !documentation
}
