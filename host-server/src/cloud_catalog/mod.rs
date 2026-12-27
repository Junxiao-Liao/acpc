mod change_stream;
mod changes;
#[cfg(target_os = "linux")]
mod chat_turns;
mod orm;
mod page;
mod path;
mod projects_store;
mod records;
mod routes;
mod schema;
pub(crate) mod server_records;
mod store;
mod store_helpers;
mod strings;
#[cfg(target_os = "linux")]
mod turn;
#[cfg(target_os = "linux")]
mod turn_payload;

#[cfg(target_os = "linux")]
pub(crate) use store::unavailable;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use axum::Router;
use uuid::Uuid;

use crate::ApiError;
use crate::config_file::invalid;
use crate::hosted_auth::HostedAuth;

#[derive(Clone)]
pub(crate) struct CatalogRoutes {
    catalog: Option<store::CloudCatalog>,
    #[cfg(target_os = "linux")]
    folder: std::path::PathBuf,
}

impl CatalogRoutes {
    pub(crate) async fn open(path: Option<&Path>) -> anyhow::Result<Self> {
        let catalog = match path {
            Some(path) => Some(store::open(path).await?),
            None => None,
        };
        if let Some(catalog) = catalog.as_ref() {
            recover_starting_attempts(catalog).await?;
        }
        Ok(routes_over(catalog, path))
    }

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

    #[cfg(target_os = "linux")]
    pub(crate) fn folder(&self) -> std::path::PathBuf {
        self.folder.clone()
    }

    pub(crate) fn server_records(&self) -> Result<server_records::ServerRecords, ApiError> {
        self.catalog
            .as_ref()
            .map(|catalog| server_records::ServerRecords::new(catalog.db()))
            .ok_or_else(store::unavailable)
    }

    #[cfg(target_os = "linux")]
    pub(crate) fn stop_turns_of(&self, owner: &str) {
        if let Some(catalog) = &self.catalog {
            catalog.live_turns.stop_all_of(owner);
        }
    }

    #[cfg(not(target_os = "linux"))]
    pub(crate) fn stop_turns_of(&self, _: &str) {}

    pub(crate) async fn ended_sign_ins(&self, now: u64) -> anyhow::Result<Vec<(Uuid, u64)>> {
        match &self.catalog {
            Some(catalog) => catalog
                .ended_sign_ins(now.cast_signed())
                .await
                .map_err(|error| anyhow::anyhow!(crate::localized_text(error.1))),
            None => Ok(Vec::new()),
        }
    }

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

    pub(crate) fn merge(&self, base: Router<HostedAuth>) -> Router<HostedAuth> {
        match &self.catalog {
            Some(catalog) => base.merge(routes::catalog_router(catalog.clone())),
            None => base,
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn all_chat_ids(&self) -> Option<std::collections::HashSet<uuid::Uuid>> {
        match self.catalog.as_ref() {
            Some(catalog) => catalog.all_chat_ids().await.ok(),
            None => None,
        }
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn go_on_waiting(&self, auth: &HostedAuth) -> anyhow::Result<()> {
        match &self.catalog {
            Some(catalog) => chat_turns::attempts::go_on_waiting(auth, catalog).await,
            None => Ok(()),
        }
    }

    #[cfg(target_os = "linux")]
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

    #[cfg(not(target_os = "linux"))]
    pub(crate) async fn shutdown(&self) {
        if let Some(catalog) = self.catalog.as_ref() {
            catalog.checkpoint_wal().await;
        }
    }
}

#[cfg(target_os = "linux")]
fn routes_over(catalog: Option<store::CloudCatalog>, path: Option<&Path>) -> CatalogRoutes {
    let folder = path.and_then(Path::parent);
    CatalogRoutes {
        catalog,
        folder: folder.unwrap_or_else(|| Path::new("/")).to_path_buf(),
    }
}

#[cfg(not(target_os = "linux"))]
fn routes_over(catalog: Option<store::CloudCatalog>, _: Option<&Path>) -> CatalogRoutes {
    CatalogRoutes { catalog }
}

#[cfg(target_os = "linux")]
async fn recover_starting_attempts(catalog: &store::CloudCatalog) -> anyhow::Result<()> {
    chat_turns::attempt_store::fail_starting_attempts(
        catalog,
        strings::HOSTED_CHAT_ATTEMPT_HOST_RESTART,
    )
    .await
}

#[cfg(not(target_os = "linux"))]
async fn recover_starting_attempts(_: &store::CloudCatalog) -> anyhow::Result<()> {
    Ok(())
}
