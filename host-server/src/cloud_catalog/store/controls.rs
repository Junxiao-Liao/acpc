use uuid::Uuid;

use crate::ApiError;

use super::super::orm;
use super::writer::{CatalogWrite, CatalogWriter, TurnWrite};
use super::{CloudCatalog, now_ms, unavailable};

impl CloudCatalog {
    #[cfg(target_os = "linux")]
    pub(crate) async fn set_chat_effort(
        &self,
        owner: &str,
        chat: Uuid,
        effort: &str,
    ) -> Result<(), ApiError> {
        self.write(|reply| {
            CatalogWrite::Turn(TurnWrite::SetChatEffort {
                owner: owner.to_owned(),
                chat,
                effort: effort.to_owned(),
                reply,
            })
        })
        .await
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn effort_options(
        &self,
        harness: &str,
        model: &str,
    ) -> Result<Option<(String, Option<String>)>, ApiError> {
        let mut db = self.db();
        let row = orm::HostedEffortOptionRow::filter(
            orm::HostedEffortOptionRow::fields()
                .harness()
                .eq(harness.to_owned())
                .and(
                    orm::HostedEffortOptionRow::fields()
                        .model()
                        .eq(model.to_owned()),
                ),
        )
        .first()
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        Ok(row.map(|row| (row.options, row.current_value)))
    }

    #[cfg(target_os = "linux")]
    pub(crate) async fn save_effort_options(
        &self,
        harness: &str,
        model: &str,
        options: &str,
        current: Option<&str>,
    ) -> Result<(), ApiError> {
        self.write(|reply| {
            CatalogWrite::Turn(TurnWrite::SaveEffortOptions {
                harness: harness.to_owned(),
                model: model.to_owned(),
                options: options.to_owned(),
                current: current.map(str::to_owned),
                reply,
            })
        })
        .await
    }
}

#[cfg(target_os = "linux")]
impl CatalogWriter {
    pub(in crate::cloud_catalog) async fn set_chat_effort(
        &self,
        owner: String,
        chat: Uuid,
        effort: String,
    ) -> Result<(), ApiError> {
        let mut db = self.db();
        orm::ChatControlPreferenceRow::upsert_by_owner_and_chat_id(owner, chat.to_string())
            .effort(Some(effort))
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        self.notices.notify_chats();
        Ok(())
    }

    pub(in crate::cloud_catalog) async fn save_effort_options(
        &self,
        harness: String,
        model: String,
        options: String,
        current: Option<String>,
    ) -> Result<(), ApiError> {
        let mut db = self.db();
        orm::HostedEffortOptionRow::upsert_by_harness_and_model(harness, model)
            .options(options)
            .current_value(current)
            .updated_at_ms(now_ms())
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
}
