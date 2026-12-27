use std::collections::{BTreeMap, BTreeSet};

use super::ServerRecords;
use crate::ApiError;
use crate::cloud_catalog::store::{immediate_transaction, int_field, text_field, unavailable};

const ALLOWLIST_TAKEN_OVER: &str = "allowlist_taken_over";

impl ServerRecords {
    pub(crate) async fn people_after_taking_over(
        &self,
        allowlist: &BTreeSet<String>,
    ) -> Result<BTreeMap<String, u64>, ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        let taken_over = toasty::sql::query("SELECT value FROM server_settings WHERE name = ?1")
            .bind(ALLOWLIST_TAKEN_OVER.to_owned())
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        if taken_over.is_empty() {
            for email in allowlist {
                toasty::sql::statement(ADD_PERSON)
                    .bind(email.clone())
                    .bind(0_i64)
                    .exec(&mut transaction)
                    .await
                    .map_err(|_| unavailable())?;
            }
            toasty::sql::statement("INSERT INTO server_settings (name, value) VALUES (?1, 'yes')")
                .bind(ALLOWLIST_TAKEN_OVER.to_owned())
                .exec(&mut transaction)
                .await
                .map_err(|_| unavailable())?;
        }
        let rows = toasty::sql::query("SELECT email, added_at FROM people")
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        transaction.commit().await.map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                let added_at = u64::try_from(int_field(row, 1)?).map_err(|_| unavailable())?;
                Ok((text_field(row, 0)?, added_at))
            })
            .collect()
    }

    pub(crate) async fn add_person(&self, email: &str, now: u64) -> Result<(), ApiError> {
        toasty::sql::statement(ADD_PERSON)
            .bind(email.to_owned())
            .bind(now.cast_signed())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn remove_person(&self, email: &str) -> Result<(), ApiError> {
        toasty::sql::statement("DELETE FROM people WHERE email = ?1")
            .bind(email.to_owned())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
}

const ADD_PERSON: &str =
    "INSERT INTO people (email, added_at) VALUES (?1, ?2) ON CONFLICT (email) DO NOTHING";
