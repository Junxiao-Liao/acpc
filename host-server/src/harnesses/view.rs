use std::collections::BTreeMap;

use serde::Serialize;

use super::Harnesses;
use super::accepted_keys::AcceptedKey;
use super::added_services::own_providers::OwnProvider;
use super::added_services::web_services::AnnouncedWebService;
use super::definitions::HarnessDefinition;
use super::model_rules;
use super::state::{EVERYBODY, SignInPlace, State, Work, at};

#[derive(Serialize)]
pub(super) struct HarnessSettings {
    providers: Vec<ProviderView>,
    own_providers: Vec<OwnProviderView>,
    formats: Vec<String>,
    web_services: Vec<WebServiceView>,
    harnesses: Vec<HarnessView>,
}

#[derive(Serialize)]
struct ProviderView {
    id: String,
    name: String,
    key_page: Option<String>,
    has_key: bool,
    is_shared: bool,
}

#[derive(Serialize)]
struct OwnProviderView {
    id: String,
    name: String,
    address: Option<String>,
    format: String,
    has_key: bool,
    is_shared: bool,
    models: usize,
}

#[derive(Serialize)]
struct WebServiceView {
    id: String,
    name: String,
    key_page: Option<String>,
    needs_key: bool,
    needs_address: bool,
    address: Option<String>,
    is_on: bool,
}

fn own_provider_view(state: &State, provider: &OwnProvider, owner: &str) -> OwnProviderView {
    let is_own = provider.owner == owner;
    let start = provider.models_start_with();
    let models = state
        .models
        .iter()
        .filter(|((owner, _), _)| *owner == provider.owner)
        .flat_map(|(_, models)| models)
        .filter(|model| model.starts_with(&start))
        .count();
    OwnProviderView {
        id: provider.id.clone(),
        name: provider.name.clone(),
        address: is_own.then(|| provider.address.clone()),
        format: provider.format.clone(),
        has_key: state.keys.contains_key(&at(&provider.owner, &provider.id)),
        is_shared: provider.is_shared(),
        models,
    }
}

fn web_service_view(state: &State, search: &AnnouncedWebService) -> WebServiceView {
    let added = state.added_web_services.get(&search.id);
    WebServiceView {
        id: search.id.clone(),
        name: search.name.clone(),
        key_page: search.key_page.clone(),
        needs_key: search.needs_key(),
        needs_address: search.needs_address(),
        address: added.and_then(|added| added.address.clone()),
        is_on: added.is_some() || search.needs_nothing(),
    }
}

#[derive(Serialize)]
struct HarnessView {
    id: String,
    name: String,
    providers: Vec<String>,
    sign_ins: Vec<SignInView>,
    is_on: bool,
    memory_mb: u64,
    fits: bool,
    version: Option<String>,
    newest_version: Option<String>,
    work: Option<Work>,
    failure: Option<String>,
    rules: Vec<String>,
    models: Vec<ModelView>,
}

#[derive(Serialize)]
struct SignInView {
    id: String,
    name: String,
    is_signed_in: bool,
    is_shared: bool,
    takes_answer: bool,
}

#[derive(Serialize)]
struct ModelView {
    id: String,
    is_offered: bool,
}

pub(super) fn settings_of(harnesses: &Harnesses, owner: &str) -> HarnessSettings {
    let formats = harnesses.formats_of_providers();
    let list = harnesses.list();
    let state = harnesses.state();
    let accepted: BTreeMap<&String, Vec<AcceptedKey>> = list
        .harnesses
        .keys()
        .map(|name| (name, state.accepted_keys(list, name)))
        .collect();
    let providers: BTreeMap<_, _> = accepted
        .values()
        .flatten()
        .map(|accepted| (&accepted.key.provider, &accepted.provider))
        .collect();
    HarnessSettings {
        providers: providers
            .into_iter()
            .map(|(id, provider)| ProviderView {
                id: id.clone(),
                name: provider.name.clone(),
                key_page: provider.key_page.clone(),
                has_key: state.keys.contains_key(&at(owner, id)),
                is_shared: state.keys.contains_key(&at(EVERYBODY, id)),
            })
            .collect(),
        own_providers: state
            .own_providers
            .values()
            .filter(|provider| provider.owner == owner || provider.is_shared())
            .map(|provider| own_provider_view(&state, provider, owner))
            .collect(),
        formats,
        web_services: state
            .web_services()
            .into_values()
            .filter(|_| owner == EVERYBODY)
            .map(|search| web_service_view(&state, search))
            .collect(),
        harnesses: list
            .harnesses
            .iter()
            .map(|(id, harness)| {
                let accepted = accepted.get(id).map_or(&[][..], Vec::as_slice);
                harness_view(&state, harnesses.0.room_mb, id, (harness, accepted), owner)
            })
            .collect(),
    }
}

fn harness_view(
    state: &State,
    room_mb: u64,
    id: &str,
    (harness, accepted): (&HarnessDefinition, &[AcceptedKey]),
    owner: &str,
) -> HarnessView {
    let progress = state.progress.get(id).cloned().unwrap_or_default();
    let rules = State::texts(&state.rules, owner, id);
    let models = State::texts(&state.models, owner, id)
        .iter()
        .filter(|model| state.may_use(accepted, harness, id, owner, model))
        .map(|model| ModelView {
            id: model.clone(),
            is_offered: model_rules::offers(rules, model),
        })
        .collect();
    HarnessView {
        id: id.to_owned(),
        name: harness.name.clone(),
        providers: accepted
            .iter()
            .map(|accepted| accepted.key.provider.clone())
            .collect(),
        sign_ins: harness
            .sign_ins
            .iter()
            .map(|sign_in| {
                let is_known = |owner| {
                    let place = SignInPlace::new(owner, id, &sign_in.id);
                    state.sign_ins.contains_key(&place)
                };
                SignInView {
                    id: sign_in.id.clone(),
                    name: sign_in.name.clone(),
                    is_signed_in: is_known(owner),
                    is_shared: is_known(EVERYBODY),
                    takes_answer: sign_in.takes_answer,
                }
            })
            .collect(),
        is_on: state.is_on(id, harness, room_mb),
        memory_mb: harness.memory_mb,
        fits: harness.memory_mb <= room_mb,
        version: state
            .installed
            .get(id)
            .map(|installed| installed.version.clone()),
        newest_version: state.newest.get(id).cloned(),
        work: progress.work,
        failure: progress.failure.filter(|_| owner == EVERYBODY),
        rules: rules.to_vec(),
        models,
    }
}
