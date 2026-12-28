use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::agent_gateway::{AgentSecret, address_from_a_container};
use crate::harnesses::accepted_keys::{AnnouncedCheck, HTTPS};
use crate::harnesses::state::{EVERYBODY, State, at};
use crate::hosted_runtime::Target;

#[derive(Clone, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct AnnouncedWebService {
    pub(in crate::harnesses) id: String,
    pub(in crate::harnesses) name: String,
    switch_variable: String,
    extensions: Vec<String>,
    origins: BTreeSet<String>,
    address_variables: Vec<String>,
    key_variables: Vec<String>,
    pub(in crate::harnesses) key_page: Option<String>,
    pub(in crate::harnesses) key_check: Option<AnnouncedCheck>,
}

#[derive(Clone)]
pub(crate) struct AddedWebService {
    pub service: String,
    pub address: Option<String>,
}

impl AnnouncedWebService {
    pub(in crate::harnesses) fn read_all(announced: &Value) -> Vec<Self> {
        announced
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|search| Self::deserialize(search).ok())
            .filter(|search| {
                search
                    .origins
                    .iter()
                    .chain(&search.key_page)
                    .all(|address| address.starts_with(HTTPS))
            })
            .collect()
    }

    pub(in crate::harnesses) const fn needs_key(&self) -> bool {
        !self.key_variables.is_empty()
    }

    pub(in crate::harnesses) const fn needs_address(&self) -> bool {
        !self.address_variables.is_empty()
    }

    pub(in crate::harnesses) const fn needs_nothing(&self) -> bool {
        !self.needs_key() && !self.needs_address()
    }

    fn apply(&self, target: &mut Target, address: Option<&str>, key: Option<&String>) {
        let extensions = self.extensions.join(",");
        target
            .environment
            .entry(self.switch_variable.clone())
            .and_modify(|names| *names = format!("{names},{extensions}"))
            .or_insert(extensions);
        target.access.may_send_to.extend(self.origins.clone());
        if let Some(address) = address.filter(|_| self.needs_address())
            && let Some(url) = address_from_a_container(address)
        {
            for variable in &self.address_variables {
                target.environment.insert(
                    variable.clone(),
                    url.as_str().trim_end_matches('/').to_owned(),
                );
            }
            let origin = url.origin().ascii_serialization();
            target.access.trusted_origins.insert(origin);
        }
        let secrets = key.into_iter().flat_map(|key| {
            self.key_variables.iter().map(|variable| AgentSecret {
                variable: variable.clone(),
                value: key.clone(),
                origins: self.origins.clone(),
            })
        });
        target.access.values.extend(secrets);
    }
}

impl State {
    pub(in crate::harnesses) fn web_services(&self) -> BTreeMap<&str, &AnnouncedWebService> {
        self.installed
            .values()
            .filter_map(|installed| installed.announced())
            .flat_map(|announced| &announced.web_services)
            .map(|search| (search.id.as_str(), search))
            .collect()
    }

    pub(in crate::harnesses) fn add_web_services(&self, harness: &str, target: &mut Target) {
        let installed = self.installed.get(harness);
        let Some(announced) = installed.and_then(|installed| installed.announced()) else {
            return;
        };
        for search in &announced.web_services {
            let added = self.added_web_services.get(&search.id);
            if added.is_some() || search.needs_nothing() {
                search.apply(
                    target,
                    added.and_then(|added| added.address.as_deref()),
                    self.keys.get(&at(EVERYBODY, &search.id)),
                );
            }
        }
    }
}
