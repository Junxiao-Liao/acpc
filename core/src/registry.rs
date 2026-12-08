use std::collections::BTreeMap;
use std::path::Path;

use anyhow::anyhow;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Registry {
    pub harnesses: BTreeMap<String, Harness>,
    #[serde(default)]
    pub handoff: Option<HandoffPolicy>,
    #[serde(default)]
    pub additional_directories: Vec<String>,
}

impl Registry {
    pub fn harness(&self, id: &str) -> anyhow::Result<&Harness> {
        self.harnesses
            .get(id)
            .ok_or_else(|| anyhow!("harness is not registered"))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffPolicy {
    pub summarize_with: String,
    pub minimum_events: u64,
}

#[derive(Deserialize)]
#[serde(tag = "transport", rename_all = "snake_case", deny_unknown_fields)]
pub enum Harness {
    Stdio {
        command: String,
        #[serde(default)]
        args: Vec<String>,
        #[serde(default)]
        env: BTreeMap<String, String>,
    },
    Remote {
        endpoint: String,
        cwd: String,
        #[serde(default)]
        bearer_token: Option<String>,
    },
}

impl Harness {
    pub fn wire_cwd<'a>(&'a self, local_cwd: &'a Path) -> anyhow::Result<&'a str> {
        match self {
            Self::Stdio { .. } => local_cwd
                .to_str()
                .ok_or_else(|| anyhow!("session cwd is not valid UTF-8")),
            Self::Remote { cwd, .. } => Ok(cwd),
        }
    }
}
