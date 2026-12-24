#[cfg(feature = "cloud-catalog")]
mod change_stream;
#[cfg(feature = "cloud-catalog")]
mod changes;
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
mod chat_turns;
#[cfg(feature = "cloud-catalog")]
mod orm;
#[cfg(feature = "cloud-catalog")]
mod page;
#[cfg(feature = "cloud-catalog")]
mod path;
#[cfg(feature = "cloud-catalog")]
mod projects_store;
#[cfg(feature = "cloud-catalog")]
mod records;
#[cfg(feature = "cloud-catalog")]
mod routes;
#[cfg(feature = "cloud-catalog")]
mod schema;
#[cfg(feature = "cloud-catalog")]
mod store;
#[cfg(feature = "cloud-catalog")]
mod store_helpers;
mod strings;
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
mod turn;
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
mod turn_admission;
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
mod turn_payload;

use std::path::Path;

use axum::Router;

use crate::hosted_auth::HostedAuth;

#[derive(Clone)]
pub(crate) struct CatalogRoutes {
    #[cfg(feature = "cloud-catalog")]
    catalog: Option<store::CloudCatalog>,
}

impl CatalogRoutes {
    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn open(path: Option<&Path>) -> anyhow::Result<Self> {
        let catalog = match path {
            Some(path) => Some(store::open(path).await?),
            None => None,
        };
        #[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
        if let Some(catalog) = catalog.as_ref() {
            chat_turns::attempt_store::fail_starting_attempts(
                catalog,
                strings::HOSTED_CHAT_ATTEMPT_HOST_RESTART,
            )
            .await?;
        }
        Ok(Self { catalog })
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(crate) async fn open(path: Option<&Path>) -> anyhow::Result<Self> {
        anyhow::ensure!(
            path.is_none(),
            rust_i18n::t!(strings::EMBEDDED_CLOUD_CATALOG_NOT_ENABLED).to_string()
        );
        Ok(Self {})
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn merge(&self, base: Router<HostedAuth>) -> Router<HostedAuth> {
        match &self.catalog {
            Some(catalog) => base.merge(routes::catalog_router(catalog.clone())),
            None => base,
        }
    }

    #[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
    pub(crate) async fn all_chat_ids(&self) -> Option<std::collections::HashSet<uuid::Uuid>> {
        match self.catalog.as_ref() {
            Some(catalog) => catalog.all_chat_ids().await.ok(),
            None => None,
        }
    }

    pub(crate) async fn shutdown(&self) {
        #[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
        if let Some(catalog) = self.catalog.as_ref() {
            chat_turns::attempt_state::shutdown_active_attempts().await;
            let _ = chat_turns::attempt_store::fail_starting_attempts(
                catalog,
                strings::HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN,
            )
            .await;
        }
        #[cfg(feature = "cloud-catalog")]
        if let Some(catalog) = self.catalog.as_ref() {
            catalog.checkpoint_wal().await;
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(crate) fn merge(&self, base: Router<HostedAuth>) -> Router<HostedAuth> {
        base
    }
}
