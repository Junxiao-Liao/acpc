use uuid::Uuid;

use super::super::orm::EndedSignInRow;
use super::writer::{CatalogWrite, CatalogWriter, RecordWrite};
use super::{CloudCatalog, int_field, text_field, unavailable};
use crate::ApiError;

impl CloudCatalog {
    pub(crate) async fn ended_sign_ins(&self, now: i64) -> Result<Vec<(Uuid, u64)>, ApiError> {
        self.write(|reply| CatalogWrite::Record(RecordWrite::ForgetExpiredSignIns { now, reply }))
            .await?;
        let mut db = self.db();
        let rows = toasty::sql::query("SELECT id, expires_at FROM ended_sign_ins")
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                let id = Uuid::parse_str(&text_field(row, 0)?).map_err(|_| unavailable())?;
                let expires_at = u64::try_from(int_field(row, 1)?).map_err(|_| unavailable())?;
                Ok((id, expires_at))
            })
            .collect()
    }

    pub(crate) async fn remember_ended_sign_in(
        &self,
        id: Uuid,
        expires_at: i64,
        now: i64,
    ) -> Result<(), ApiError> {
        self.write(|reply| {
            CatalogWrite::Record(RecordWrite::RememberEndedSignIn {
                id,
                expires_at,
                now,
                reply,
            })
        })
        .await
    }
}

impl CatalogWriter {
    pub(in crate::cloud_catalog) async fn remember_ended_sign_in(
        &self,
        id: Uuid,
        expires_at: i64,
        now: i64,
    ) -> Result<(), ApiError> {
        self.forget_expired_sign_ins(now).await?;
        let mut db = self.db();
        EndedSignInRow::upsert_by_id(id.to_string())
            .expires_at(expires_at)
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(super) async fn forget_expired_sign_ins(&self, now: i64) -> Result<(), ApiError> {
        let mut db = self.db();
        toasty::sql::statement("DELETE FROM ended_sign_ins WHERE expires_at <= ?1")
            .bind(now)
            .exec(&mut db)
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
}
