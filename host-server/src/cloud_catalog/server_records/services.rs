use super::ServerRecords;
use crate::ApiError;
use crate::cloud_catalog::store::{optional_text, text_field, unavailable};
use crate::harnesses::{AddedWebService, OwnProvider};

impl ServerRecords {
    pub(crate) async fn own_providers(&self) -> Result<Vec<OwnProvider>, ApiError> {
        let rows =
            toasty::sql::query("SELECT owner, provider, name, address, format FROM own_providers")
                .exec(&mut self.db())
                .await
                .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(OwnProvider {
                    owner: text_field(row, 0)?,
                    id: text_field(row, 1)?,
                    name: text_field(row, 2)?,
                    address: text_field(row, 3)?,
                    format: text_field(row, 4)?,
                })
            })
            .collect()
    }

    pub(crate) async fn save_own_provider(&self, provider: &OwnProvider) -> Result<(), ApiError> {
        toasty::sql::statement(
            "INSERT INTO own_providers (owner, provider, name, address, format)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (owner, provider) DO UPDATE
             SET name = excluded.name, address = excluded.address, format = excluded.format",
        )
        .bind(provider.owner.clone())
        .bind(provider.id.clone())
        .bind(provider.name.clone())
        .bind(provider.address.clone())
        .bind(provider.format.clone())
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn forget_own_provider(
        &self,
        owner: &str,
        provider: &str,
    ) -> Result<(), ApiError> {
        toasty::sql::statement("DELETE FROM own_providers WHERE owner = ?1 AND provider = ?2")
            .bind(owner.to_owned())
            .bind(provider.to_owned())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn added_web_services(&self) -> Result<Vec<AddedWebService>, ApiError> {
        let rows = toasty::sql::query("SELECT service, address FROM web_services")
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(AddedWebService {
                    service: text_field(row, 0)?,
                    address: optional_text(row, 1)?,
                })
            })
            .collect()
    }

    pub(crate) async fn save_web_service(&self, added: &AddedWebService) -> Result<(), ApiError> {
        toasty::sql::statement(
            "INSERT INTO web_services (service, address) VALUES (?1, NULLIF(?2, ''))
             ON CONFLICT (service) DO UPDATE SET address = excluded.address",
        )
        .bind(added.service.clone())
        .bind(added.address.clone().unwrap_or_default())
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn forget_web_service(&self, service: &str) -> Result<(), ApiError> {
        toasty::sql::statement("DELETE FROM web_services WHERE service = ?1")
            .bind(service.to_owned())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
}
