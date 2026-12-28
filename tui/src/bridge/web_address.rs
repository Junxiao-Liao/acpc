use anyhow::anyhow;
use rust_i18n::t;
use url::{Host, Url};

use crate::strings::bridge;

pub(crate) fn server_origin(web_address: &str) -> anyhow::Result<String> {
    let typed = web_address.trim();
    let address = if has_scheme(typed) {
        typed.to_owned()
    } else {
        format!("https://{typed}")
    };
    Url::parse(&address)
        .ok()
        .filter(is_trusted)
        .map(|url| url.origin().ascii_serialization())
        .ok_or_else(|| anyhow!(t!(bridge::INVALID_WEB_ADDRESS).to_string()))
}

fn has_scheme(address: &str) -> bool {
    address.split_once("://").is_some_and(|(scheme, _)| {
        scheme
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || "+-.".contains(character))
    })
}

fn is_trusted(url: &Url) -> bool {
    let is_protected = match url.scheme() {
        "https" => url.host().is_some(),
        "http" => is_this_computer(url),
        _ => false,
    };
    is_protected && url.username().is_empty() && url.password().is_none()
}

fn is_this_computer(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(address)) => address.is_loopback(),
        Some(Host::Ipv6(address)) => address.is_loopback(),
        Some(Host::Domain(name)) => name == "localhost",
        None => false,
    }
}
