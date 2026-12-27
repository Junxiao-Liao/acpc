use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::Deserialize;

use crate::agent_gateway::{AgentAccess, AgentSecret};
use crate::harnesses::InstalledVersion;

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Target {
    pub image: String,
    pub command: String,
    #[serde(default)]
    pub args: Vec<String>,
    #[serde(default)]
    pub environment: BTreeMap<String, String>,
    #[serde(default)]
    pub home_files: BTreeMap<String, String>,
    #[serde(default)]
    pub default_model: String,
    #[serde(default)]
    pub access: AgentAccess,
    #[serde(default = "usual_memory_mb")]
    pub memory_mb: u64,
    #[serde(default)]
    pub models: BTreeMap<String, ModelBudget>,
    #[serde(skip)]
    pub installed: Option<Arc<InstalledVersion>>,
    #[serde(skip)]
    pub keys: Vec<KeyForModels>,
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ModelBudget {
    pub tokenizer: String,
    pub context_tokens: usize,
    pub reserve_tokens: usize,
}

#[derive(Clone)]
pub(crate) struct KeyForModels {
    pub models: BTreeSet<String>,
    pub secret: AgentSecret,
}

const fn usual_memory_mb() -> u64 {
    1024
}

impl Target {
    pub(super) fn access_for(&self, model: Option<&str>) -> AgentAccess {
        let mut access = self.access.clone();
        let mut variables = BTreeSet::new();
        access.values = self
            .keys
            .iter()
            .filter(|key| model.is_none_or(|model| key.models.contains(model)))
            .filter(|key| variables.insert(&key.secret.variable))
            .map(|key| key.secret.clone())
            .collect();
        access
    }
}

#[derive(Default)]
pub(crate) struct Offers {
    pub targets: BTreeMap<String, Target>,
    pub default_harness: Option<String>,
}

impl Offers {
    pub(crate) fn target<'a>(&'a self, name: Option<&'a str>) -> Option<(&'a str, &'a Target)> {
        let name = name.or(self.default_harness.as_deref())?;
        self.targets
            .get_key_value(name)
            .map(|(name, target)| (name.as_str(), target))
    }

    pub(crate) fn with_model<'a>(
        &'a self,
        harness: Option<&'a str>,
        model: Option<&'a str>,
    ) -> Option<(&'a str, &'a Target, &'a str)> {
        let (name, target) = self.target(harness)?;
        let model = model.unwrap_or(&target.default_model);
        target
            .models
            .contains_key(model)
            .then_some((name, target, model))
    }

    pub(crate) fn has_models(&self) -> bool {
        self.targets
            .values()
            .any(|target| !target.models.is_empty())
    }
}
