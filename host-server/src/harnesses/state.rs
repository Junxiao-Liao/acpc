use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::accepted_keys::{AcceptedKey, accepted_keys};
use super::added_services::own_providers::OwnProvider;
use super::added_services::web_services::AddedWebService;
use super::definitions::{HarnessDefinition, HarnessList, SignInUse};
use super::installed::InstalledVersion;
use super::model_rules;
use super::sign_ins::RunningSignIn;
use crate::agent_gateway::{AgentAccess, AgentSecret, SignIn};
use crate::hosted_runtime::{Credential, HarnessSignIn, KeyForModels, ModelBudget, Offers, Target};

pub(crate) const EVERYBODY: &str = "everybody";

pub(super) type ByOwner<T> = BTreeMap<(String, String), T>;

#[derive(Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Work {
    Waiting,
    Downloading,
    ReadingModels,
}

#[derive(Clone, Default)]
pub(super) struct Progress {
    pub work: Option<Work>,
    pub failure: Option<String>,
}

#[derive(Default)]
pub(super) struct State {
    pub keys: ByOwner<String>,
    pub own_providers: ByOwner<OwnProvider>,
    pub added_web_services: BTreeMap<String, AddedWebService>,
    pub rules: ByOwner<Vec<String>>,
    pub models: ByOwner<Vec<String>>,
    pub sign_ins: BTreeMap<SignInPlace, Arc<HarnessSignIn>>,
    pub signing_in: BTreeMap<SignInPlace, RunningSignIn>,
    pub switches: BTreeMap<String, bool>,
    pub installed: BTreeMap<String, Arc<InstalledVersion>>,
    pub newest: BTreeMap<String, String>,
    pub progress: BTreeMap<String, Progress>,
    pub offers: BTreeMap<String, Arc<Offers>>,
}

pub(super) fn at(owner: &str, name: &str) -> (String, String) {
    (owner.to_owned(), name.to_owned())
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SignInPlace {
    pub owner: String,
    pub harness: String,
    pub sign_in: String,
}

impl SignInPlace {
    pub(super) fn new(owner: &str, harness: &str, sign_in: &str) -> Self {
        Self {
            owner: owner.to_owned(),
            harness: harness.to_owned(),
            sign_in: sign_in.to_owned(),
        }
    }
}

impl State {
    pub(super) fn accepted_keys(&self, list: &HarnessList, name: &str) -> Vec<AcceptedKey> {
        let Some(definition) = list.harnesses.get(name) else {
            return Vec::new();
        };
        let installed = self
            .installed
            .get(name)
            .filter(|_| definition.announces_keys);
        let announced = installed.and_then(|installed| installed.announced());
        accepted_keys(
            list,
            definition,
            announced.map_or(&[], |announced| &announced.providers),
        )
    }

    pub(super) fn may_use(
        &self,
        accepted: &[AcceptedKey],
        harness: &HarnessDefinition,
        name: &str,
        owner: &str,
        model: &str,
    ) -> bool {
        accepted.iter().any(|AcceptedKey { key, .. }| {
            model.starts_with(&key.models_start_with)
                && self.keys.contains_key(&at(owner, &key.provider))
        }) || harness.sign_ins.iter().any(|sign_in| {
            model.starts_with(&sign_in.models_start_with)
                && self
                    .sign_ins
                    .contains_key(&SignInPlace::new(owner, name, &sign_in.id))
        }) || self
            .own_providers_of(owner)
            .any(|provider| model.starts_with(&provider.models_start_with()))
    }

    pub(super) fn is_on(&self, name: &str, definition: &HarnessDefinition, room_mb: u64) -> bool {
        self.switches
            .get(name)
            .copied()
            .unwrap_or(definition.memory_mb <= room_mb)
    }

    pub(super) fn texts<'a>(
        texts: &'a ByOwner<Vec<String>>,
        owner: &str,
        name: &str,
    ) -> &'a [String] {
        texts.get(&at(owner, name)).map_or(&[], Vec::as_slice)
    }

    fn models_with_a_key(&self, list: &HarnessList, owner: &str, name: &str) -> Vec<KeyForModels> {
        let Some(definition) = list.harnesses.get(name) else {
            return Vec::new();
        };
        let rules = Self::texts(&self.rules, owner, name);
        let models = Self::texts(&self.models, owner, name);
        let models_from = |start: &str| {
            models
                .iter()
                .filter(|model| model.starts_with(start) && model_rules::offers(rules, model))
                .cloned()
                .collect()
        };
        let sign_ins = definition.sign_ins.iter().filter_map(|sign_in| {
            let place = SignInPlace::new(owner, name, &sign_in.id);
            Some(KeyForModels {
                credential: Credential::SignIn(Arc::clone(self.sign_ins.get(&place)?)),
                models: models_from(&sign_in.models_start_with),
            })
        });
        let accepted = self.accepted_keys(list, name);
        let keys = accepted.into_iter().filter_map(|accepted| {
            let AcceptedKey { key, provider } = accepted;
            let value = self.keys.get(&at(owner, &key.provider))?;
            Some(KeyForModels {
                credential: Credential::Key(AgentSecret {
                    variable: key.variable,
                    value: value.clone(),
                    origins: provider.origins,
                }),
                models: models_from(&key.models_start_with),
            })
        });
        let own_providers = self
            .how_to_add_providers(name)
            .into_iter()
            .flat_map(|_| self.own_providers_of(owner))
            .filter_map(|provider| {
                let key = self.keys.get(&at(owner, &provider.id));
                Some(KeyForModels {
                    credential: provider.credential(key)?,
                    models: models_from(&provider.models_start_with()),
                })
            });
        own_providers.chain(sign_ins).chain(keys).collect()
    }

    pub(super) fn offers_for(&self, list: &HarnessList, room_mb: u64, person: &str) -> Offers {
        let mut targets = list.own.clone();
        targets.extend(
            list.harnesses
                .iter()
                .filter(|(name, definition)| self.is_on(name, definition, room_mb))
                .filter_map(|(name, _)| Some((name.clone(), self.offer(list, name, person)?))),
        );
        let has_models = |name: &&String| {
            targets
                .get(*name)
                .is_some_and(|target| !target.models.is_empty())
        };
        let default_harness = list
            .order
            .iter()
            .find(has_models)
            .or_else(|| list.order.iter().find(|name| targets.contains_key(*name)))
            .cloned();
        Offers {
            targets,
            default_harness,
        }
    }

    fn offer(&self, list: &HarnessList, name: &str, person: &str) -> Option<Target> {
        let mut taken = BTreeSet::new();
        let mut keys = self.models_with_a_key(list, person, name);
        keys.extend(self.models_with_a_key(list, EVERYBODY, name));
        for key in &mut keys {
            key.models.retain(|model| taken.insert(model.clone()));
        }
        keys.retain(|key| !key.models.is_empty());
        let default_model = [person, EVERYBODY]
            .into_iter()
            .find_map(|owner| self.first_model(owner, name, &taken))?;
        let mut target = self.target(list, name, keys, default_model)?;
        self.add_web_services(name, &mut target);
        Some(target)
    }

    fn first_model(&self, owner: &str, name: &str, offered: &BTreeSet<String>) -> Option<String> {
        let rules = Self::texts(&self.rules, owner, name);
        let models = Self::texts(&self.models, owner, name);
        let first_of = |rules: &[String]| {
            models
                .iter()
                .find(|model| offered.contains(*model) && model_rules::offers(rules, model))
                .cloned()
        };
        match rules {
            [] => first_of(&[]),
            rules => rules
                .iter()
                .find_map(|rule| first_of(std::slice::from_ref(rule))),
        }
    }

    pub(super) fn key_owners(&self) -> BTreeSet<String> {
        let keys = self.keys.keys().map(|(owner, _)| owner);
        let sign_ins = self.sign_ins.keys().map(|place| &place.owner);
        let own_providers = self.own_providers.keys().map(|(owner, _)| owner);
        keys.chain(sign_ins).chain(own_providers).cloned().collect()
    }

    pub(super) fn forget(&mut self, person: &str) {
        self.keys.retain(|(owner, _), _| owner != person);
        self.own_providers.retain(|(owner, _), _| owner != person);
        self.rules.retain(|(owner, _), _| owner != person);
        self.models.retain(|(owner, _), _| owner != person);
        self.signing_in.retain(|place, _| place.owner != person);
        for (place, sign_in) in &self.sign_ins {
            if place.owner == person {
                sign_in.gateway.retire();
            }
        }
        self.sign_ins.retain(|place, _| place.owner != person);
    }

    pub(super) fn target_to_sign_in(
        &self,
        list: &HarnessList,
        name: &str,
        sign_in: &SignInUse,
        gateway: &Arc<SignIn>,
    ) -> Option<Target> {
        let mut target = self.target(list, name, Vec::new(), String::new())?;
        target.args.clone_from(&sign_in.args);
        target.home_files.extend(sign_in.home_files.clone());
        target
            .access
            .may_send_to
            .extend(sign_in.signs_in_at.clone());
        target.access.sign_ins.push(Arc::clone(gateway));
        Some(target)
    }

    pub(super) fn target_without_keys(&self, list: &HarnessList, name: &str) -> Option<Target> {
        self.target(list, name, Vec::new(), String::new())
    }

    pub(super) fn target_to_read_models(
        &self,
        list: &HarnessList,
        name: &str,
        owner: &str,
    ) -> Option<Target> {
        let keys = self.models_with_a_key(list, owner, name);
        if keys.is_empty() {
            return None;
        }
        let mut target = self.target(list, name, keys, String::new())?;
        target.models.clear();
        Some(target)
    }

    fn target(
        &self,
        list: &HarnessList,
        name: &str,
        keys: Vec<KeyForModels>,
        default_model: String,
    ) -> Option<Target> {
        let definition = list.harnesses.get(name)?;
        let models: BTreeMap<String, ModelBudget> = keys
            .iter()
            .flat_map(|key| &key.models)
            .map(|model| (model.clone(), definition.budget.clone()))
            .collect();
        let mut target = Target {
            image: String::new(),
            command: definition.command.clone(),
            args: definition.args.clone(),
            default_model,
            access: AgentAccess {
                may_send_to: definition.may_send_to.clone(),
                trusted_origins: definition.trusted_origins.clone(),
                ..AgentAccess::default()
            },
            memory_mb: definition.memory_mb,
            models,
            installed: Some(Arc::clone(self.installed.get(name)?)),
            keys,
            environment: definition.environment.clone(),
            home_files: definition.home_files.clone(),
        };
        self.add_own_providers(name, &mut target);
        Some(target)
    }
}
