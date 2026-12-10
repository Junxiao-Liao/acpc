use std::collections::BTreeMap;
use std::path::PathBuf;

use acpc_protocol::capabilities::HarnessLoginConfig;
use serde::Deserialize;

use crate::registry::HandoffPolicy;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RegistryDocument {
    pub harnesses: BTreeMap<String, HarnessEntry>,
    pub catalog: Option<PathBuf>,
    #[serde(default)]
    pub handoff: Option<HandoffPolicy>,
    #[serde(default)]
    pub additional_directories: Vec<String>,
}

#[derive(Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum HarnessEntry {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
        #[serde(default)]
        login: Option<HarnessLoginConfig>,
        #[serde(default)]
        consumer_subscription: bool,
    },
    Remote {
        endpoint: String,
        cwd: String,
        #[serde(default)]
        bearer_token: Option<String>,
        #[serde(default)]
        consumer_subscription: bool,
    },
    Registry {
        agent_id: String,
        version: String,
        distribution: Distribution,
        #[serde(default)]
        binary_root: Option<PathBuf>,
        #[serde(default)]
        sha256: Option<String>,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
        #[serde(default)]
        login: Option<HarnessLoginConfig>,
        #[serde(default)]
        consumer_subscription: bool,
    },
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Distribution {
    Binary,
    Npx,
    Uvx,
}
