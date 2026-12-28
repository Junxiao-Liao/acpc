use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::definitions::{HarnessDefinition, HarnessList, KeyCheck, KeyUse, Provider};

pub(super) const PROVIDERS_ANNOUNCED: &str = "acpc/providers";
const PLACE_OF_THE_KEY: &str = "{key}";
const HTTPS: &str = "https://";

pub(super) struct AcceptedKey {
    pub key: KeyUse,
    pub provider: Provider,
}

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnnouncedProvider {
    id: String,
    name: String,
    variable: String,
    origins: BTreeSet<String>,
    models_start_with: String,
    key_page: Option<String>,
    key_check: Option<AnnouncedCheck>,
}

#[derive(Clone, Deserialize, Serialize)]
struct AnnouncedCheck {
    address: String,
    headers: BTreeMap<String, String>,
}

impl AnnouncedProvider {
    pub(super) fn read_all(announced: &Value) -> Vec<Self> {
        announced
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|provider| Self::deserialize(provider).ok())
            .filter(Self::uses_only_https)
            .collect()
    }

    fn uses_only_https(&self) -> bool {
        let check = self.key_check.as_ref().map(|check| &check.address);
        self.origins
            .iter()
            .chain(&self.key_page)
            .chain(check)
            .all(|address| address.starts_with(HTTPS))
    }

    fn accepted(&self) -> AcceptedKey {
        AcceptedKey {
            key: KeyUse {
                provider: self.id.clone(),
                variable: self.variable.clone(),
                models_start_with: self.models_start_with.clone(),
            },
            provider: Provider {
                name: self.name.clone(),
                origins: self.origins.clone(),
                key_page: self.key_page.clone(),
                check: self.key_check.as_ref().and_then(AnnouncedCheck::key_check),
            },
        }
    }
}

impl AnnouncedCheck {
    fn key_check(&self) -> Option<KeyCheck> {
        let mut headers = self.headers.clone();
        let (header, before_key) = headers.iter().find_map(|(name, value)| {
            let before_key = value.strip_suffix(PLACE_OF_THE_KEY)?;
            Some((name.clone(), before_key.to_owned()))
        })?;
        headers.remove(&header);
        Some(KeyCheck {
            address: self.address.clone(),
            header,
            before_key,
            headers,
        })
    }
}

pub(super) fn accepted_keys(
    list: &HarnessList,
    definition: &HarnessDefinition,
    announced: &[AnnouncedProvider],
) -> Vec<AcceptedKey> {
    let listed = definition.keys.iter().filter_map(|key| {
        Some(AcceptedKey {
            key: key.clone(),
            provider: list.providers.get(&key.provider)?.clone(),
        })
    });
    listed
        .chain(announced.iter().map(AnnouncedProvider::accepted))
        .collect()
}
