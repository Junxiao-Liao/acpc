use std::collections::BTreeSet;

use reqwest::Url;
use serde::Deserialize;
use uuid::Uuid;

use super::rules::{HiddenSecret, Rules, origin_of};
use super::strings::{NOT_AN_ORIGIN, SECRET_NOT_SET};
use crate::config_file::invalid;

#[derive(Clone, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct AgentAccess {
    pub secrets: Vec<SecretVariable>,
    pub may_send_to: BTreeSet<String>,
    pub trusted_origins: BTreeSet<String>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SecretVariable {
    pub variable: String,
    pub value_env: String,
    pub origins: BTreeSet<String>,
}

pub(crate) struct AgentPass {
    pub variables: Vec<(String, String)>,
    pub rules: Rules,
}

impl AgentAccess {
    pub(crate) fn check(&self, field: &str) -> anyhow::Result<()> {
        let origins = self
            .secrets
            .iter()
            .flat_map(|secret| &secret.origins)
            .chain(&self.may_send_to)
            .chain(&self.trusted_origins);
        for origin in origins {
            anyhow::ensure!(is_origin(origin), invalid(field, NOT_AN_ORIGIN));
        }
        self.pass(field).map(drop)
    }

    pub(crate) fn pass(&self, field: &str) -> anyhow::Result<AgentPass> {
        let secrets = self
            .secrets
            .iter()
            .map(|secret| secret.hide(field))
            .collect::<anyhow::Result<Vec<_>>>()?;
        let variables = self
            .secrets
            .iter()
            .zip(&secrets)
            .map(|(secret, hidden)| (secret.variable.clone(), hidden.placeholder.clone()))
            .collect();
        let origins_of_secrets = secrets.iter().flat_map(|secret| secret.origins.clone());
        Ok(AgentPass {
            variables,
            rules: Rules {
                may_send_to: origins_of_secrets
                    .chain(self.may_send_to.iter().cloned())
                    .collect(),
                trusted_origins: self.trusted_origins.clone(),
                secrets,
            },
        })
    }
}

impl SecretVariable {
    fn hide(&self, field: &str) -> anyhow::Result<HiddenSecret> {
        let value = std::env::var(&self.value_env)
            .ok()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| invalid(field, SECRET_NOT_SET))?;
        acpc_core::diagnostics::register_secret(&value);
        Ok(HiddenSecret {
            placeholder: format!("acpc-hidden-{}", Uuid::new_v4().simple()),
            value,
            origins: self.origins.clone(),
        })
    }
}

fn is_origin(text: &str) -> bool {
    Url::parse(text)
        .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && origin_of(&url) == text)
}
