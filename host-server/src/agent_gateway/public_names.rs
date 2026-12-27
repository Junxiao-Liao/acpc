use std::net::SocketAddr;

use acpc_core::approvals::public_addresses::is_public_address;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use rust_i18n::t;

use super::strings::NOT_A_PUBLIC_ADDRESS;

pub(super) struct PublicNames;

impl Resolve for PublicNames {
    fn resolve(&self, name: Name) -> Resolving {
        Box::pin(async move {
            let found: Vec<SocketAddr> = tokio::net::lookup_host((name.as_str(), 0))
                .await?
                .filter(|address| is_public_address(address.ip()))
                .collect();
            if found.is_empty() {
                return Err(t!(NOT_A_PUBLIC_ADDRESS).into_owned().into());
            }
            let found: Addrs = Box::new(found.into_iter());
            Ok(found)
        })
    }
}
