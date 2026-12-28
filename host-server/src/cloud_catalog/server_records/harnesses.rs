use super::ServerRecords;
use crate::ApiError;
use crate::cloud_catalog::store::{immediate_transaction, int_field, text_field, unavailable};

pub(crate) struct StoredKey {
    pub owner: String,
    pub provider: String,
    pub sealed: String,
}

pub(crate) struct StoredText {
    pub owner: String,
    pub harness: String,
    pub text: String,
}

#[derive(Clone, Copy)]
pub(crate) enum HarnessTexts {
    ModelRules,
    Models,
}

impl HarnessTexts {
    const fn read(self) -> &'static str {
        match self {
            Self::ModelRules => {
                "SELECT owner, harness, rule FROM harness_model_rules ORDER BY owner, harness, place"
            }
            Self::Models => {
                "SELECT owner, harness, model FROM harness_models ORDER BY owner, harness, place"
            }
        }
    }

    const fn forget(self) -> &'static str {
        match self {
            Self::ModelRules => "DELETE FROM harness_model_rules WHERE owner = ?1 AND harness = ?2",
            Self::Models => "DELETE FROM harness_models WHERE owner = ?1 AND harness = ?2",
        }
    }

    const fn add(self) -> &'static str {
        match self {
            Self::ModelRules => {
                "INSERT INTO harness_model_rules (owner, harness, place, rule) VALUES (?1, ?2, ?3, ?4)"
            }
            Self::Models => {
                "INSERT INTO harness_models (owner, harness, place, model) VALUES (?1, ?2, ?3, ?4)"
            }
        }
    }
}

const TABLES_OF_A_PERSON: [&str; 5] = [
    "DELETE FROM harness_sign_ins WHERE owner = ?1",
    "DELETE FROM provider_keys WHERE owner = ?1",
    "DELETE FROM own_providers WHERE owner = ?1",
    "DELETE FROM harness_model_rules WHERE owner = ?1",
    "DELETE FROM harness_models WHERE owner = ?1",
];

impl ServerRecords {
    pub(crate) async fn provider_keys(&self) -> Result<Vec<StoredKey>, ApiError> {
        let rows = toasty::sql::query("SELECT owner, provider, sealed FROM provider_keys")
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(StoredKey {
                    owner: text_field(row, 0)?,
                    provider: text_field(row, 1)?,
                    sealed: text_field(row, 2)?,
                })
            })
            .collect()
    }

    pub(crate) async fn save_provider_key(&self, key: StoredKey) -> Result<(), ApiError> {
        toasty::sql::statement(
            "INSERT INTO provider_keys (owner, provider, sealed) VALUES (?1, ?2, ?3)
             ON CONFLICT (owner, provider) DO UPDATE SET sealed = excluded.sealed",
        )
        .bind(key.owner)
        .bind(key.provider)
        .bind(key.sealed)
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn forget_provider_key(
        &self,
        owner: &str,
        provider: &str,
    ) -> Result<(), ApiError> {
        toasty::sql::statement("DELETE FROM provider_keys WHERE owner = ?1 AND provider = ?2")
            .bind(owner.to_owned())
            .bind(provider.to_owned())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn harness_texts(
        &self,
        kind: HarnessTexts,
    ) -> Result<Vec<StoredText>, ApiError> {
        let rows = toasty::sql::query(kind.read())
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| {
                Ok(StoredText {
                    owner: text_field(row, 0)?,
                    harness: text_field(row, 1)?,
                    text: text_field(row, 2)?,
                })
            })
            .collect()
    }

    pub(crate) async fn replace_harness_texts(
        &self,
        kind: HarnessTexts,
        owner: &str,
        harness: &str,
        texts: &[String],
    ) -> Result<(), ApiError> {
        let mut db = self.db();
        let mut transaction = immediate_transaction(&mut db).await?;
        toasty::sql::statement(kind.forget())
            .bind(owner.to_owned())
            .bind(harness.to_owned())
            .exec(&mut transaction)
            .await
            .map_err(|_| unavailable())?;
        for (place, text) in (0_i64..).zip(texts) {
            toasty::sql::statement(kind.add())
                .bind(owner.to_owned())
                .bind(harness.to_owned())
                .bind(place)
                .bind(text.clone())
                .exec(&mut transaction)
                .await
                .map_err(|_| unavailable())?;
        }
        transaction.commit().await.map_err(|_| unavailable())
    }

    pub(crate) async fn harness_switches(&self) -> Result<Vec<(String, bool)>, ApiError> {
        let rows = toasty::sql::query("SELECT harness, is_on FROM harness_switches")
            .exec(&mut self.db())
            .await
            .map_err(|_| unavailable())?;
        rows.iter()
            .map(|row| Ok((text_field(row, 0)?, int_field(row, 1)? != 0)))
            .collect()
    }

    pub(crate) async fn switch_harness(&self, harness: &str, is_on: bool) -> Result<(), ApiError> {
        toasty::sql::statement(
            "INSERT INTO harness_switches (harness, is_on) VALUES (?1, ?2)
             ON CONFLICT (harness) DO UPDATE SET is_on = excluded.is_on",
        )
        .bind(harness.to_owned())
        .bind(i64::from(is_on))
        .exec(&mut self.db())
        .await
        .map_err(|_| unavailable())?;
        Ok(())
    }

    pub(crate) async fn forget_harness_settings_of(&self, owner: &str) -> Result<(), ApiError> {
        for table in TABLES_OF_A_PERSON {
            toasty::sql::statement(table)
                .bind(owner.to_owned())
                .exec(&mut self.db())
                .await
                .map_err(|_| unavailable())?;
        }
        Ok(())
    }
}
