use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use super::definitions::{HarnessDefinition, HarnessList};
use super::installed::InstalledVersion;
use super::model_rules;
use crate::agent_gateway::{AgentAccess, AgentSecret};
use crate::hosted_runtime::{KeyForModels, ModelBudget, Offers, Target};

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
    pub rules: ByOwner<Vec<String>>,
    pub models: ByOwner<Vec<String>>,
    pub switches: BTreeMap<String, bool>,
    pub installed: BTreeMap<String, Arc<InstalledVersion>>,
    pub newest: BTreeMap<String, String>,
    pub progress: BTreeMap<String, Progress>,
    pub offers: BTreeMap<String, Arc<Offers>>,
}

pub(super) fn at(owner: &str, name: &str) -> (String, String) {
    (owner.to_owned(), name.to_owned())
}

impl State {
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
        definition
            .keys
            .iter()
            .filter_map(|key| {
                let value = self.keys.get(&at(owner, &key.provider))?;
                let provider = list.providers.get(&key.provider)?;
                Some(KeyForModels {
                    secret: AgentSecret {
                        variable: key.variable.clone(),
                        value: value.clone(),
                        origins: provider.origins.clone(),
                    },
                    models: models
                        .iter()
                        .filter(|model| {
                            model.starts_with(&key.models_start_with)
                                && model_rules::offers(rules, model)
                        })
                        .cloned()
                        .collect(),
                })
            })
            .collect()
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
        self.target(list, name, keys, default_model)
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
        self.keys.keys().map(|(owner, _)| owner.clone()).collect()
    }

    pub(super) fn forget(&mut self, person: &str) {
        self.keys.retain(|(owner, _), _| owner != person);
        self.rules.retain(|(owner, _), _| owner != person);
        self.models.retain(|(owner, _), _| owner != person);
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
        self.target(list, name, keys, String::new())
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
        Some(Target {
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
        })
    }
}
