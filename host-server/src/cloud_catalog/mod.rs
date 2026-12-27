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
mod server_records;
#[cfg(feature = "cloud-catalog")]
mod store;
#[cfg(feature = "cloud-catalog")]
mod store_helpers;
mod strings;
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
mod turn;
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
mod turn_payload;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use axum::Router;
use uuid::Uuid;

use crate::ApiError;
use crate::config_file::invalid;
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
        if let Some(catalog) = catalog.as_ref() {
            recover_starting_attempts(catalog).await?;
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
    pub(crate) async fn people(
        &self,
        allowlist: &BTreeSet<String>,
    ) -> anyhow::Result<BTreeMap<String, u64>> {
        self.server_records()
            .map_err(|_| invalid("admin", strings::ADMIN_NEEDS_DATABASE))?
            .people_after_taking_over(allowlist)
            .await
            .map_err(|error| anyhow::anyhow!(crate::localized_text(error.1)))
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(crate) async fn people(
        &self,
        _: &BTreeSet<String>,
    ) -> anyhow::Result<BTreeMap<String, u64>> {
        Err(invalid("admin", strings::ADMIN_NEEDS_DATABASE))
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn server_records(&self) -> Result<server_records::ServerRecords, ApiError> {
        self.catalog
            .as_ref()
            .map(|catalog| server_records::ServerRecords::new(catalog.db()))
            .ok_or_else(store::unavailable)
    }

    #[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
    pub(crate) fn stop_turns_of(&self, owner: &str) {
        if let Some(catalog) = &self.catalog {
            catalog.live_turns.stop_all_of(owner);
        }
    }

    #[cfg(all(feature = "cloud-catalog", not(target_os = "linux")))]
    pub(crate) fn stop_turns_of(&self, _: &str) {}

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn ended_sign_ins(&self, now: u64) -> anyhow::Result<Vec<(Uuid, u64)>> {
        match &self.catalog {
            Some(catalog) => catalog
                .ended_sign_ins(now.cast_signed())
                .await
                .map_err(|error| anyhow::anyhow!(crate::localized_text(error.1))),
            None => Ok(Vec::new()),
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(crate) async fn ended_sign_ins(&self, _: u64) -> anyhow::Result<Vec<(Uuid, u64)>> {
        Ok(Vec::new())
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) async fn remember_ended_sign_in(
        &self,
        id: Uuid,
        expires_at: u64,
        now: u64,
    ) -> Result<(), ApiError> {
        match &self.catalog {
            Some(catalog) => {
                catalog
                    .remember_ended_sign_in(id, expires_at.cast_signed(), now.cast_signed())
                    .await
            }
            None => Ok(()),
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(crate) async fn remember_ended_sign_in(
        &self,
        _: Uuid,
        _: u64,
        _: u64,
    ) -> Result<(), ApiError> {
        Ok(())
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

    #[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
    pub(crate) async fn go_on_waiting(&self, auth: &HostedAuth) -> anyhow::Result<()> {
        match &self.catalog {
            Some(catalog) => chat_turns::attempts::go_on_waiting(auth, catalog).await,
            None => Ok(()),
        }
    }

    #[cfg(all(not(feature = "cloud-catalog"), target_os = "linux"))]
    pub(crate) async fn go_on_waiting(&self, _: &HostedAuth) -> anyhow::Result<()> {
        Ok(())
    }

    #[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
    pub(crate) async fn shutdown(&self) {
        if let Some(catalog) = self.catalog.as_ref() {
            catalog.live_turns.end_all().await;
            let _ = chat_turns::attempt_store::fail_starting_attempts(
                catalog,
                strings::HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN,
            )
            .await;
            catalog.checkpoint_wal().await;
        }
    }

    #[cfg(all(feature = "cloud-catalog", not(target_os = "linux")))]
    pub(crate) async fn shutdown(&self) {
        if let Some(catalog) = self.catalog.as_ref() {
            catalog.checkpoint_wal().await;
        }
    }

    #[cfg(not(feature = "cloud-catalog"))]
    pub(crate) async fn shutdown(&self) {}

    #[cfg(not(feature = "cloud-catalog"))]
    pub(crate) fn merge(&self, base: Router<HostedAuth>) -> Router<HostedAuth> {
        base
    }
}

#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
async fn recover_starting_attempts(catalog: &store::CloudCatalog) -> anyhow::Result<()> {
    chat_turns::attempt_store::fail_starting_attempts(
        catalog,
        strings::HOSTED_CHAT_ATTEMPT_HOST_RESTART,
    )
    .await
}

#[cfg(all(feature = "cloud-catalog", not(target_os = "linux")))]
async fn recover_starting_attempts(_: &store::CloudCatalog) -> anyhow::Result<()> {
    Ok(())
}
