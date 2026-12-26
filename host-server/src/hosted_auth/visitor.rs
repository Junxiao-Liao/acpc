use std::net::{IpAddr, SocketAddr};

use axum::http::HeaderMap;

const TUNNEL_VISITOR: &str = "cf-connecting-ip";
const PROXY_VISITOR: &str = "x-acpc-visitor-address";

pub(super) fn visitor_address(peer: SocketAddr, headers: &HeaderMap) -> Option<IpAddr> {
    let peer = peer.ip().to_canonical();
    if !peer.is_loopback() {
        return Some(peer);
    }
    let name = [TUNNEL_VISITOR, PROXY_VISITOR]
        .into_iter()
        .find(|name| headers.contains_key(*name))?;
    Some(only_address(headers, name).unwrap_or(peer))
}

fn only_address(headers: &HeaderMap, name: &str) -> Option<IpAddr> {
    let mut values = headers.get_all(name).iter();
    let value = values.next().filter(|_| values.next().is_none())?;
    value.to_str().ok()?.trim().parse().ok()
}
