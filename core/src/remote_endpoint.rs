use std::net::IpAddr;

use anyhow::{anyhow, ensure};
use reqwest::header::HeaderValue;

pub(crate) fn validate_endpoint(raw: &str) -> anyhow::Result<reqwest::Url> {
    let endpoint = reqwest::Url::parse(raw).map_err(|_| anyhow!("invalid ACP endpoint"))?;
    ensure!(
        endpoint.username().is_empty() && endpoint.password().is_none(),
        "invalid ACP endpoint"
    );
    ensure!(
        endpoint.query().is_none() && endpoint.fragment().is_none(),
        "invalid ACP endpoint"
    );
    let host = endpoint
        .host_str()
        .ok_or_else(|| anyhow!("invalid ACP endpoint"))?;
    let path = endpoint.path();
    ensure!(
        path == "/acp" || path.ends_with("/acp"),
        "invalid ACP endpoint"
    );
    match endpoint.scheme() {
        "https" | "wss" => {}
        "http" | "ws" => {
            ensure!(
                loopback_host(host),
                "plaintext ACP endpoint requires a loopback host"
            );
        }
        _ => return Err(anyhow!("unsupported ACP endpoint scheme")),
    }
    Ok(endpoint)
}

fn loopback_host(host: &str) -> bool {
    if host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let host = host
        .strip_prefix('[')
        .and_then(|host| host.strip_suffix(']'))
        .unwrap_or(host);
    host.parse::<IpAddr>()
        .is_ok_and(|address| address.is_loopback())
}

pub(crate) fn authorization(token: Option<&str>) -> anyhow::Result<Option<HeaderValue>> {
    let Some(token) = token else {
        return Ok(None);
    };
    let mut header = HeaderValue::from_str(&format!("Bearer {token}"))
        .map_err(|_| anyhow!("invalid ACP bearer token"))?;
    header.set_sensitive(true);
    Ok(Some(header))
}
