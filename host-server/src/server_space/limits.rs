use axum::http::StatusCode;
use rust_i18n::t;
use serde::{Deserialize, Serialize};

use super::BYTES_PER_MB;
use super::disk::Disk;
use super::strings::{LIMIT_TOO_SMALL, LIMITS_IN_WRONG_ORDER};
use crate::cloud_catalog::server_records::ServerRecords;
use crate::{ApiError, DetailedError};

const LEAST_MB: u64 = 10;
const CHAT: &str = "space_per_chat_mb";
const PERSON: &str = "space_per_person_mb";
const EVERYBODY: &str = "space_for_everybody_mb";

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SpaceLimits {
    pub chat_mb: u64,
    pub person_mb: u64,
    pub everybody_mb: u64,
}

impl SpaceLimits {
    pub(super) fn usual(disk: Disk) -> Self {
        let everybody_mb = (disk.total / BYTES_PER_MB / 2).max(LEAST_MB);
        let person_mb = everybody_mb.min(2000);
        Self {
            chat_mb: person_mb.min(500),
            person_mb,
            everybody_mb,
        }
    }

    pub(super) async fn read(records: &ServerRecords, disk: Disk) -> Result<Self, ApiError> {
        let usual = Self::usual(disk);
        let stored = async |name, usual| {
            let stored = records.setting(name).await?;
            Ok::<_, ApiError>(stored.and_then(|text| text.parse().ok()).unwrap_or(usual))
        };
        Ok(Self {
            chat_mb: stored(CHAT, usual.chat_mb).await?,
            person_mb: stored(PERSON, usual.person_mb).await?,
            everybody_mb: stored(EVERYBODY, usual.everybody_mb).await?,
        })
    }

    pub(super) async fn save(self, records: &ServerRecords) -> Result<(), ApiError> {
        records
            .save_settings(&[
                (CHAT, self.chat_mb.to_string()),
                (PERSON, self.person_mb.to_string()),
                (EVERYBODY, self.everybody_mb.to_string()),
            ])
            .await
    }

    pub(super) fn check(self) -> Result<(), DetailedError> {
        let refused = |text: String| Err(DetailedError(StatusCode::BAD_REQUEST, text));
        if self.chat_mb < LEAST_MB {
            return refused(t!(LIMIT_TOO_SMALL, least = LEAST_MB).into_owned());
        }
        if self.chat_mb > self.person_mb || self.person_mb > self.everybody_mb {
            return refused(t!(LIMITS_IN_WRONG_ORDER).into_owned());
        }
        Ok(())
    }
}
