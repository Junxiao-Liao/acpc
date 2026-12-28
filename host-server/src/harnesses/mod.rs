mod accepted_keys;
mod added_services;
mod announcements;
mod definitions;
mod installed;
mod key_check;
mod model_rules;
mod routes;
mod sealed;
mod sign_in_routes;
mod sign_ins;
mod state;
mod strings;
mod view;
mod work;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rust_i18n::t;
use tokio::sync::mpsc;

use self::definitions::Provider;
use self::sealed::Seal;
use self::state::{State, Work, at};
use self::strings::RECORDS_UNREADABLE;
use self::work::Job;
use crate::ApiError;
use crate::cloud_catalog::server_records::ServerRecords;
use crate::cloud_catalog::server_records::harnesses::{HarnessTexts, StoredKey};
use crate::hosted_runtime::{AgentPlaces, AgentStarter, Offers};

pub(crate) use added_services::own_providers::OwnProvider;
pub(crate) use added_services::web_services::AddedWebService;
pub(crate) use definitions::HarnessList;
pub(crate) use installed::InstalledVersion;
pub(crate) use routes::{Scope, router};
pub(crate) use state::EVERYBODY;

const WAITING_JOBS: usize = 256;

#[derive(Clone)]
pub(crate) struct StoredSettings {
    records: ServerRecords,
    seal: Seal,
}

impl StoredSettings {
    pub(crate) fn new(records: ServerRecords, signing_key: &[u8; 32]) -> anyhow::Result<Self> {
        Ok(Self {
            records,
            seal: Seal::new(signing_key)?,
        })
    }
}

#[derive(Clone)]
pub(crate) struct Harnesses(Arc<Inner>);

struct Inner {
    list: HarnessList,
    room_mb: u64,
    stored: Option<StoredSettings>,
    state: Mutex<State>,
    jobs: mpsc::Sender<Job>,
    starter: AgentStarter,
    places: AgentPlaces,
}

impl Harnesses {
    pub(crate) async fn open(
        starter: AgentStarter,
        places: AgentPlaces,
        room_mb: u64,
        stored: Option<StoredSettings>,
    ) -> anyhow::Result<Self> {
        let list = starter.settings().harness_list().await?;
        let state = match &stored {
            Some(stored) => read(stored, &list)
                .await
                .map_err(|_| anyhow::anyhow!(t!(RECORDS_UNREADABLE).into_owned()))?,
            None => State::default(),
        };
        let (jobs, received) = mpsc::channel(WAITING_JOBS);
        let harnesses = Self(Arc::new(Inner {
            list,
            room_mb,
            stored,
            state: Mutex::new(state),
            jobs,
            starter: starter.clone(),
            places: places.clone(),
        }));
        work::start(harnesses.clone(), starter, places, received)?;
        Ok(harnesses)
    }

    fn list(&self) -> &HarnessList {
        &self.0.list
    }

    fn provider(&self, id: &str) -> Option<Provider> {
        let state = self.state();
        let names = self.list().harnesses.keys();
        names
            .flat_map(|name| state.accepted_keys(self.list(), name))
            .find(|accepted| accepted.key.provider == id)
            .map(|accepted| accepted.provider)
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change<T>(&self, change: impl FnOnce(&mut State) -> T) -> T {
        let mut state = self.state();
        state.offers.clear();
        change(&mut state)
    }

    fn stored(&self) -> Result<&StoredSettings, ApiError> {
        self.0
            .stored
            .as_ref()
            .ok_or_else(crate::cloud_catalog::unavailable)
    }

    fn ask_for(&self, job: Job) {
        self.change(|state| {
            let progress = state.progress.entry(job.harness().to_owned()).or_default();
            progress.work.get_or_insert(Work::Waiting);
        });
        drop(self.0.jobs.try_send(job));
    }

    pub(crate) fn offers_for(&self, person: &str) -> Arc<Offers> {
        let mut state = self.state();
        if let Some(known) = state.offers.get(person) {
            return Arc::clone(known);
        }
        let offers = Arc::new(state.offers_for(self.list(), self.0.room_mb, person));
        state.offers.insert(person.to_owned(), Arc::clone(&offers));
        offers
    }

    async fn save_key(&self, owner: &str, provider: &str, key: String) -> Result<(), ApiError> {
        let stored = self.stored()?;
        let sealed = stored
            .seal
            .close(&belongs_to(owner, provider), &key)
            .map_err(|_| crate::cloud_catalog::unavailable())?;
        stored
            .records
            .save_provider_key(StoredKey {
                owner: owner.to_owned(),
                provider: provider.to_owned(),
                sealed,
            })
            .await?;
        self.change(|state| state.keys.insert(at(owner, provider), key));
        self.read_models_again(owner, Some(provider));
        Ok(())
    }

    async fn forget_key(&self, owner: &str, provider: &str) -> Result<(), ApiError> {
        self.stored()?
            .records
            .forget_provider_key(owner, provider)
            .await?;
        self.change(|state| state.keys.remove(&at(owner, provider)));
        Ok(())
    }

    fn formats_of_providers(&self) -> Vec<String> {
        let state = self.state();
        let names = self.list().harnesses.keys();
        names
            .filter_map(|name| state.how_to_add_providers(name))
            .max_by_key(|how| how.formats.len())
            .map_or_default(|how| how.formats.clone())
    }

    fn new_provider_id(&self, owner: &str, name: &str) -> String {
        let built_in: Vec<_> = {
            let state = self.state();
            let names = self.list().harnesses.keys();
            names
                .flat_map(|name| state.accepted_keys(self.list(), name))
                .map(|accepted| accepted.key.provider)
                .collect()
        };
        self.state()
            .new_provider_id(owner, name, |id| built_in.iter().any(|known| known == id))
    }

    async fn save_own_provider(
        &self,
        provider: OwnProvider,
        key: Option<String>,
    ) -> Result<(), ApiError> {
        let (owner, id) = (provider.owner.clone(), provider.id.clone());
        self.stored()?.records.save_own_provider(&provider).await?;
        self.change(|state| state.own_providers.insert(at(&owner, &id), provider));
        if let Some(key) = key {
            self.save_key(&owner, &id, key).await?;
        }
        self.read_models_of_own_providers(&owner);
        Ok(())
    }

    async fn forget_own_provider(&self, provider: &OwnProvider) -> Result<(), ApiError> {
        let (owner, id) = (&provider.owner, &provider.id);
        self.stored()?
            .records
            .forget_own_provider(owner, id)
            .await?;
        self.change(|state| state.own_providers.remove(&at(owner, id)));
        self.forget_key(owner, id).await
    }

    fn read_models_of_own_providers(&self, owner: &str) {
        for harness in self.list().harnesses.keys() {
            if self.state().how_to_add_providers(harness).is_some() {
                self.ask_for(Job::ReadModels {
                    harness: harness.clone(),
                    owner: owner.to_owned(),
                });
            }
        }
    }

    async fn add_web_service(
        &self,
        added: AddedWebService,
        key: Option<String>,
    ) -> Result<(), ApiError> {
        if let Some(key) = key {
            self.save_key(EVERYBODY, &added.service, key).await?;
        }
        self.stored()?.records.save_web_service(&added).await?;
        self.change(|state| {
            state
                .added_web_services
                .insert(added.service.clone(), added)
        });
        Ok(())
    }

    async fn forget_web_service(&self, service: &str) -> Result<(), ApiError> {
        self.stored()?.records.forget_web_service(service).await?;
        self.change(|state| state.added_web_services.remove(service));
        self.forget_key(EVERYBODY, service).await
    }

    fn read_models_again(&self, owner: &str, provider: Option<&str>) {
        for name in self.list().harnesses.keys() {
            let accepted = self.state().accepted_keys(self.list(), name);
            if accepted
                .iter()
                .any(|it| provider.is_none_or(|provider| provider == it.key.provider))
            {
                self.ask_for(Job::ReadModels {
                    harness: name.clone(),
                    owner: owner.to_owned(),
                });
            }
        }
    }

    async fn save_rules(
        &self,
        owner: &str,
        harness: &str,
        rules: Vec<String>,
    ) -> Result<(), ApiError> {
        self.stored()?
            .records
            .replace_harness_texts(HarnessTexts::ModelRules, owner, harness, &rules)
            .await?;
        self.change(|state| state.rules.insert(at(owner, harness), rules));
        Ok(())
    }

    async fn save_models(
        &self,
        owner: &str,
        harness: &str,
        models: Vec<String>,
    ) -> Result<(), ApiError> {
        self.stored()?
            .records
            .replace_harness_texts(HarnessTexts::Models, owner, harness, &models)
            .await?;
        self.change(|state| state.models.insert(at(owner, harness), models));
        Ok(())
    }

    async fn switch(&self, harness: &str, is_on: bool) -> Result<(), ApiError> {
        self.stored()?
            .records
            .switch_harness(harness, is_on)
            .await?;
        self.change(|state| state.switches.insert(harness.to_owned(), is_on));
        if is_on {
            self.ask_for(Job::Prepare(harness.to_owned()));
        }
        Ok(())
    }

    pub(crate) async fn forget_person(&self, person: &str) -> Result<(), ApiError> {
        if let Ok(stored) = self.stored() {
            stored.records.forget_harness_settings_of(person).await?;
        }
        self.change(|state| state.forget(person));
        Ok(())
    }
}

fn belongs_to(owner: &str, provider: &str) -> String {
    format!("{owner}\n{provider}")
}

async fn read(stored: &StoredSettings, list: &HarnessList) -> Result<State, ApiError> {
    let StoredSettings { records, seal } = stored;
    let keys = records.provider_keys().await?;
    let mut state = State {
        keys: keys
            .into_iter()
            .filter_map(|key| {
                let value = seal.open(&belongs_to(&key.owner, &key.provider), &key.sealed)?;
                Some(((key.owner, key.provider), value))
            })
            .collect(),
        own_providers: records
            .own_providers()
            .await?
            .into_iter()
            .map(|provider| (at(&provider.owner, &provider.id), provider))
            .collect(),
        added_web_services: records
            .added_web_services()
            .await?
            .into_iter()
            .map(|added| (added.service.clone(), added))
            .collect(),
        switches: records.harness_switches().await?.into_iter().collect(),
        ..State::default()
    };
    for rule in records.harness_texts(HarnessTexts::ModelRules).await? {
        let rules = state.rules.entry((rule.owner, rule.harness));
        rules.or_default().push(rule.text);
    }
    for model in records.harness_texts(HarnessTexts::Models).await? {
        let models = state.models.entry((model.owner, model.harness));
        models.or_default().push(model.text);
    }
    for sign_in in records.harness_sign_ins().await? {
        let harness = list.harnesses.get(&sign_in.harness);
        let definition =
            harness.and_then(|it| it.sign_ins.iter().find(|it| it.id == sign_in.sign_in));
        if let Some(definition) = definition
            && let Some((place, sign_in)) = stored.open_sign_in(&sign_in, definition)
        {
            state.sign_ins.insert(place, sign_in);
        }
    }
    Ok(state)
}
