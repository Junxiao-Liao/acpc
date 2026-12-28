use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use serde::Deserialize;
use serde_json::Value;

use crate::agent_gateway::{AgentAccess, AgentSecret, SignIn};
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
    pub credential: Credential,
}

#[derive(Clone)]
pub(crate) enum Credential {
    Key(AgentSecret),
    SignIn(Arc<HarnessSignIn>),
    OwnProvider(OwnProviderAccess),
}

#[derive(Clone)]
pub(crate) struct OwnProviderAccess {
    pub id: String,
    pub announcement: Value,
    pub origin: String,
    pub is_trusted: bool,
    pub secret: Option<AgentSecret>,
}

pub(crate) struct HarnessSignIn {
    pub gateway: Arc<SignIn>,
    pub files: BTreeMap<String, Vec<u8>>,
}

const fn usual_memory_mb() -> u64 {
    1024
}

impl Target {
    fn credentials_for(&self, model: Option<&str>) -> impl Iterator<Item = &Credential> {
        self.keys
            .iter()
            .filter(move |key| model.is_none_or(|model| key.models.contains(model)))
            .map(|key| &key.credential)
    }

    fn sign_in_for(&self, model: Option<&str>) -> Option<&Arc<HarnessSignIn>> {
        self.credentials_for(model)
            .find_map(|credential| match credential {
                Credential::SignIn(sign_in) => Some(sign_in),
                Credential::Key(_) | Credential::OwnProvider(_) => None,
            })
    }

    pub(super) fn access_for(&self, model: Option<&str>) -> AgentAccess {
        let mut access = self.access.clone();
        let mut variables = BTreeSet::new();
        for credential in self.credentials_for(model) {
            if let Credential::OwnProvider(provider) = credential {
                access.may_send_to.insert(provider.origin.clone());
                if provider.is_trusted {
                    access.trusted_origins.insert(provider.origin.clone());
                }
            }
            let secret = match credential {
                Credential::Key(secret) => Some(secret),
                Credential::OwnProvider(provider) => provider.secret.as_ref(),
                Credential::SignIn(_) => None,
            };
            if let Some(secret) = secret
                && variables.insert(&secret.variable)
            {
                access.values.push(secret.clone());
            }
        }
        if let Some(sign_in) = self.sign_in_for(model) {
            access.sign_ins.push(Arc::clone(&sign_in.gateway));
        }
        access
    }

    pub(super) fn home_files_for(&self, model: Option<&str>) -> BTreeMap<String, Vec<u8>> {
        let own = self.home_files.iter();
        let mut files: BTreeMap<_, _> = own
            .map(|(path, text)| (path.clone(), text.clone().into_bytes()))
            .collect();
        if let Some(sign_in) = self.sign_in_for(model) {
            files.extend(sign_in.files.clone());
        }
        files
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
