use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::ensure;
use rust_i18n::t;
use serde::Deserialize;

use super::strings::{UNKNOWN_HARNESS, UNKNOWN_PROVIDER};
use crate::hosted_runtime::{ModelBudget, Target};

const KNOWN: &str = include_str!("known_harnesses.toml");

#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct HarnessList {
    pub providers: BTreeMap<String, Provider>,
    pub harnesses: BTreeMap<String, HarnessDefinition>,
    #[serde(skip)]
    pub own: BTreeMap<String, Target>,
    #[serde(skip)]
    pub order: Vec<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Provider {
    pub name: String,
    pub origins: BTreeSet<String>,
    pub key_page: Option<String>,
    pub check: Option<KeyCheck>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KeyCheck {
    pub address: String,
    pub header: String,
    #[serde(default)]
    pub before_key: String,
    #[serde(default)]
    pub headers: BTreeMap<String, String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct HarnessDefinition {
    pub name: String,
    pub download: Download,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
    #[serde(default)]
    pub home_files: BTreeMap<String, String>,
    pub memory_mb: u64,
    #[serde(default)]
    pub keys: Vec<KeyUse>,
    #[serde(default)]
    pub sign_ins: Vec<SignInUse>,
    #[serde(default)]
    pub may_send_to: BTreeSet<String>,
    #[serde(default)]
    pub trusted_origins: BTreeSet<String>,
    #[serde(default = "usual_budget")]
    pub budget: ModelBudget,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct KeyUse {
    pub provider: String,
    pub variable: String,
    pub models_start_with: String,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SignInUse {
    pub id: String,
    pub name: String,
    pub models_start_with: String,
    pub args: Vec<String>,
    pub files: Vec<String>,
    #[serde(default)]
    pub home_files: BTreeMap<String, String>,
    pub token_address: String,
    pub token_is_for: BTreeSet<String>,
    #[serde(default)]
    pub signs_in_at: BTreeSet<String>,
    #[serde(default)]
    pub takes_answer: bool,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum Download {
    Registry {
        agent: String,
        #[serde(default = "official_registry")]
        address: String,
    },
    Github {
        repository: String,
        assets: BTreeMap<String, String>,
    },
}

fn official_registry() -> String {
    acpc_core::acp_registry::OFFICIAL_ACP_REGISTRY_URL.to_owned()
}

fn usual_budget() -> ModelBudget {
    ModelBudget {
        tokenizer: "o200k_base".to_owned(),
        context_tokens: 64 * 1024,
        reserve_tokens: 8 * 1024,
    }
}

impl HarnessList {
    pub(crate) async fn open(own: Option<&Path>, wanted: &[String]) -> anyhow::Result<Self> {
        let mut list: Self = toml::from_str(KNOWN)?;
        if let Some(own) = own {
            let own: Self = crate::config_file::read(own).await?;
            list.providers.extend(own.providers);
            list.harnesses.extend(own.harnesses);
        }
        for harness in wanted {
            ensure!(
                list.harnesses.contains_key(harness),
                t!(UNKNOWN_HARNESS, name = harness).into_owned()
            );
        }
        list.harnesses.retain(|name, _| wanted.contains(name));
        for harness in list.harnesses.values() {
            for key in &harness.keys {
                ensure!(
                    list.providers.contains_key(&key.provider),
                    t!(UNKNOWN_PROVIDER, name = key.provider).into_owned()
                );
            }
        }
        Ok(list)
    }
}
