use std::collections::BTreeMap;

use reqwest::Url;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::agent_gateway::{AgentSecret, address_from_a_container};
use crate::harnesses::state::{EVERYBODY, State, at};
use crate::hosted_runtime::{Credential, OwnProviderAccess, Target};

const LONGEST_NAME: usize = 60;

#[derive(Clone, Deserialize, Serialize)]
pub(crate) struct HowToAddProviders {
    variable: String,
    pub(in crate::harnesses) formats: Vec<String>,
}

#[derive(Clone)]
pub(crate) struct OwnProvider {
    pub owner: String,
    pub id: String,
    pub name: String,
    pub address: String,
    pub format: String,
}

impl OwnProvider {
    pub(in crate::harnesses) fn models_start_with(&self) -> String {
        format!("{}/", self.id)
    }

    pub(in crate::harnesses) fn origin(&self) -> Option<String> {
        address_from_a_container(&self.address).map(|url| url.origin().ascii_serialization())
    }

    pub(in crate::harnesses) fn is_shared(&self) -> bool {
        self.owner == EVERYBODY
    }

    fn key_variable(&self) -> String {
        format!(
            "OWN_PROVIDER_{}",
            self.id.to_ascii_uppercase().replace('-', "_")
        )
    }

    fn announcement(&self, address: &Url, has_key: bool) -> Value {
        json!({
            "id": self.id,
            "name": self.name,
            "baseUrl": address.as_str().trim_end_matches('/'),
            "format": self.format,
            "variable": has_key.then(|| self.key_variable()),
        })
    }

    pub(in crate::harnesses) fn credential(&self, key: Option<&String>) -> Option<Credential> {
        let address = address_from_a_container(&self.address)?;
        let origin = address.origin().ascii_serialization();
        Some(Credential::OwnProvider(OwnProviderAccess {
            id: self.id.clone(),
            announcement: self.announcement(&address, key.is_some()),
            secret: key.map(|key| AgentSecret {
                variable: self.key_variable(),
                value: key.clone(),
                origins: [origin.clone()].into(),
            }),
            is_trusted: self.is_shared(),
            origin,
        }))
    }
}

pub(in crate::harnesses) fn clean_name(typed: &str) -> Option<String> {
    let name = typed.trim();
    let fits = !name.is_empty()
        && name.chars().count() <= LONGEST_NAME
        && !name.chars().any(char::is_control);
    fits.then(|| name.to_owned())
}

pub(in crate::harnesses) fn clean_address(typed: &str, may_be_private: bool) -> Option<String> {
    let url = Url::parse(typed.trim()).ok()?;
    let has_scheme = url.scheme() == "https" || (may_be_private && url.scheme() == "http");
    let is_plain = url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && url.query().is_none()
        && url.fragment().is_none();
    (has_scheme && is_plain).then(|| url.as_str().trim_end_matches('/').to_owned())
}

fn id_from(name: &str, is_shared: bool, is_taken: impl Fn(&str) -> bool) -> String {
    let words: Vec<_> = name
        .to_ascii_lowercase()
        .split(|character: char| !character.is_ascii_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_owned)
        .collect();
    let words = if words.is_empty() {
        "provider".to_owned()
    } else {
        words.join("-")
    };
    let first = match (is_shared, words.starts_with("my-")) {
        (true, true) => format!("shared-{words}"),
        (true, false) => words,
        (false, _) => format!("my-{words}"),
    };
    (1..)
        .map(|number| match number {
            1 => first.clone(),
            number => format!("{first}-{number}"),
        })
        .find(|id| !is_taken(id))
        .unwrap_or(first)
}

impl State {
    pub(in crate::harnesses) fn how_to_add_providers(
        &self,
        harness: &str,
    ) -> Option<&HowToAddProviders> {
        self.installed
            .get(harness)?
            .announced()?
            .own_providers
            .as_ref()
    }

    pub(in crate::harnesses) fn own_providers_of<'a>(
        &'a self,
        owner: &'a str,
    ) -> impl Iterator<Item = &'a OwnProvider> {
        self.own_providers
            .values()
            .filter(move |provider| provider.owner == owner)
    }

    pub(in crate::harnesses) fn new_provider_id(
        &self,
        owner: &str,
        name: &str,
        is_built_in: impl Fn(&str) -> bool,
    ) -> String {
        id_from(name, owner == EVERYBODY, |id| {
            is_built_in(id) || self.own_providers.contains_key(&at(owner, id))
        })
    }

    pub(in crate::harnesses) fn add_own_providers(&self, harness: &str, target: &mut Target) {
        let own: Vec<_> = target
            .keys
            .iter()
            .filter_map(|key| match &key.credential {
                Credential::OwnProvider(provider) => {
                    Some((provider.id.clone(), provider.announcement.clone()))
                }
                _ => None,
            })
            .collect::<BTreeMap<_, _>>()
            .into_values()
            .collect();
        if let Some(how) = self.how_to_add_providers(harness)
            && !own.is_empty()
        {
            target
                .environment
                .insert(how.variable.clone(), Value::Array(own).to_string());
        }
    }
}
