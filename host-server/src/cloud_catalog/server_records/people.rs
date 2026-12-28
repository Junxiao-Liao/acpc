use std::collections::BTreeMap;

use super::ServerRecords;
use crate::ApiError;
use crate::cloud_catalog::store::{immediate_transaction, int_field, text_field, unavailable};
use crate::hosted_auth::Account;

const ADMIN_OF_THE_SETTINGS: &str = "admin_of_the_settings";
const KEEP_ACCOUNT: &str = "INSERT INTO accounts (name, password_hash, password_set_at, added_at)
     VALUES (?1, ?2, ?3, ?4)
     ON CONFLICT (name) DO UPDATE SET
         password_hash = excluded.password_hash,
         password_set_at = excluded.password_set_at";

fn time_field(row: &toasty::stmt::Value, index: usize) -> Result<u64, ApiError> {
    u64::try_from(int_field(row, index)?).map_err(|_| unavailable())
}

fn keeping(name: &str, account: &Account) -> toasty::sql::Statement {
    toasty::sql::statement(KEEP_ACCOUNT)
        .bind(name.to_owned())
        .bind(account.password_hash.clone())
        .bind(account.password_set_at.cast_signed())
        .bind(account.added_at.cast_signed())
}

impl ServerRecords {
    pub(crate) async fn accounts_with_admin(
        &self,
        admin: &str,
        account: &Account,
    ) -> Result<BTreeMap<String, Account>, ApiError> {
        let from_settings = format!("{admin} {}", account.password_hash);
        if self.setting(ADMIN_OF_THE_SETTINGS).await?.as_ref() != Some(&from_settings) {
            self.keep_account(admin, account).await?;
            self.save_settings(&[(ADMIN_OF_THE_SETTINGS, from_settings)])
                .await?;
        }
        let rows = toasty::sql::query(
            "SELECT name, password_hash, password_set_at, added_at FROM accounts",
        )
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                let account = Account {
                    password_hash: text_field(row, 1)?,
                    password_set_at: time_field(row, 2)?,
                    added_at: time_field(row, 3)?,
                };
                Ok((text_field(row, 0)?, account))
            })
            .collect()
    }

    pub(crate) async fn keep_account(&self, name: &str, account: &Account) -> Result<(), ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        keeping(name, account)
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        transaction.commit().await.map_err(|_| unavailable())
    }

    pub(crate) async fn remove_account(&self, name: &str) -> Result<(), ApiError> {
        toasty::sql::statement("DELETE FROM accounts WHERE name = ?1")
            .bind(name.to_owned())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }
}
