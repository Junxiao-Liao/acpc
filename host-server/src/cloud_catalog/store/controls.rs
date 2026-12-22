use uuid::Uuid;

use crate::ApiError;

use super::super::orm;
use super::{CloudCatalog, now_ms, unavailable};

impl CloudCatalog {
    #[cfg(target_os = "linux")]
    pub(crate) async fn set_chat_effort(
        &self,
        owner: &str,
        chat: Uuid,
        effort: &str,
    ) -> Result<(), ApiError> {
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        orm::ChatControlPreferenceRow::upsert_by_owner_and_chat_id(
            owner.to_owned(),
            chat.to_string(),
        )
        .effort(Some(effort.to_owned()))
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        self.changes.send_replace(());
        Ok(())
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
        let _guard = self.writer.lock().await;
        let mut db = self.db();
        orm::HostedEffortOptionRow::upsert_by_harness_and_model(
            harness.to_owned(),
            model.to_owned(),
        )
        .options(options.to_owned())
        .current_value(current.map(str::to_owned))
        .updated_at_ms(now_ms())
        .exec(&mut db)
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }
}
