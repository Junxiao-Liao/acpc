use super::ServerRecords;
use crate::ApiError;
use crate::cloud_catalog::store::{text_field, unavailable};

pub(crate) struct StoredSignIn {
    pub owner: String,
    pub harness: String,
    pub sign_in: String,
    pub sealed: String,
}

impl ServerRecords {
    pub(crate) async fn harness_sign_ins(&self) -> Result<Vec<StoredSignIn>, ApiError> {
        let rows =
            toasty::sql::query("SELECT owner, harness, sign_in, sealed FROM harness_sign_ins")
                .exec(&mut self.db())
                .await
                .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(StoredSignIn {
                    owner: text_field(row, 0)?,
                    harness: text_field(row, 1)?,
                    sign_in: text_field(row, 2)?,
                    sealed: text_field(row, 3)?,
                })
            })
            .collect()
    }

    pub(crate) async fn save_harness_sign_in(&self, stored: StoredSignIn) -> Result<(), ApiError> {
        toasty::sql::statement(
            "INSERT INTO harness_sign_ins (owner, harness, sign_in, sealed) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (owner, harness, sign_in) DO UPDATE SET sealed = excluded.sealed",
        )
        .bind(stored.owner)
        .bind(stored.harness)
        .bind(stored.sign_in)
        .bind(stored.sealed)
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn forget_harness_sign_in(
        &self,
        owner: &str,
        harness: &str,
        sign_in: &str,
    ) -> Result<(), ApiError> {
        toasty::sql::statement(
            "DELETE FROM harness_sign_ins WHERE owner = ?1 AND harness = ?2 AND sign_in = ?3",
        )
        .bind(owner.to_owned())
        .bind(harness.to_owned())
        .bind(sign_in.to_owned())
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }
}
