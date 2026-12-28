use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};

use reqwest::Url;

pub(super) const NAME_IN_CONTAINERS: &str = "acpc-server.internal";
const NAMES_OF_THIS_COMPUTER: [&str; 3] = ["localhost", "127.0.0.1", "[::1]"];

pub(super) fn addresses() -> [SocketAddr; 2] {
    [
        (Ipv4Addr::LOCALHOST, 0).into(),
        (Ipv6Addr::LOCALHOST, 0).into(),
    ]
}

pub(crate) fn address_from_a_container(address: &str) -> Option<Url> {
    let mut url = Url::parse(address).ok()?;
    let is_here = url
        .host_str()
        .is_some_and(|host| NAMES_OF_THIS_COMPUTER.contains(&host));
    if is_here {
        url.set_host(Some(NAME_IN_CONTAINERS)).ok()?;
    }
    Some(url)
}
