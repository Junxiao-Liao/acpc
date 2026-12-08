use std::collections::BTreeMap;
use std::path::Path;

use anyhow::anyhow;
use serde::Deserialize;

pub struct Registry {
    pub harnesses: BTreeMap<String, Harness>,
    pub handoff: Option<HandoffPolicy>,
    pub additional_directories: Vec<String>,
}

impl Registry {
    pub fn harness(&self, id: &str) -> anyhow::Result<&Harness> {
        self.harnesses
            .get(id)
            .ok_or_else(|| anyhow!("harness is not registered"))
    }
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HandoffPolicy {
    pub summarize_with: String,
    pub minimum_events: u64,
}

#[derive(Clone)]
pub enum Harness {
    Stdio {
        command: String,
        args: Vec<String>,
        env: BTreeMap<String, String>,
        binary_sha256: Option<String>,
    },
    Remote {
        endpoint: String,
        cwd: String,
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
