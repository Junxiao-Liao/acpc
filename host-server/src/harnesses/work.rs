use std::collections::BTreeMap;
use std::time::Duration;

use acpc_core::diagnostics::redact_secrets;
use anyhow::{anyhow, ensure};
use reqwest::Client;
use rust_i18n::t;
use tokio::sync::mpsc;

use super::Harnesses;
use super::accepted_keys::{AnnouncedProvider, PROVIDERS_ANNOUNCED};
use super::definitions::HarnessDefinition;
use super::installed::HarnessFolder;
use super::state::{EVERYBODY, Progress, Work};
use super::strings::{LOG_INSTALLED, NO_MODELS, NOT_INSTALLED, NOT_PREPARED};
use crate::downloads::{self, Release};
use crate::hosted_runtime::{AgentPlaces, AgentStart, AgentStarter};
use crate::server_log;

const TIME_BETWEEN_LOOKS: Duration = Duration::from_secs(24 * 60 * 60);
const LONGEST_START: Duration = Duration::from_secs(120);

pub(super) enum Job {
    Prepare(String),
    Update(String),
    ReadModels { harness: String, owner: String },
}

impl Job {
    pub(super) fn harness(&self) -> &str {
        match self {
            Self::Prepare(harness) | Self::Update(harness) | Self::ReadModels { harness, .. } => {
                harness
            }
        }
    }
}

struct Worker {
    harnesses: Harnesses,
    starter: AgentStarter,
    places: AgentPlaces,
    client: Client,
    folders: BTreeMap<String, HarnessFolder>,
}

pub(super) fn start(
    harnesses: Harnesses,
    starter: AgentStarter,
    places: AgentPlaces,
    jobs: mpsc::Receiver<Job>,
) -> anyhow::Result<()> {
    let folders: BTreeMap<_, _> = harnesses
        .list()
        .harnesses
        .keys()
        .map(|name| {
            (
                name.clone(),
                HarnessFolder::of(&starter.settings().folder, name),
            )
        })
        .collect();
    for (name, folder) in &folders {
        if let Some(installed) = folder.keep_newest() {
            harnesses.change(|state| state.installed.insert(name.clone(), installed));
        }
    }
    let worker = Worker {
        harnesses,
        starter,
        places,
        client: downloads::client()?,
        folders,
    };
    if !worker.folders.is_empty() {
        tokio::spawn(worker.work(jobs));
    }
    Ok(())
}

impl Worker {
    async fn work(self, mut jobs: mpsc::Receiver<Job>) {
        for harness in self.folders.keys() {
            self.run(Job::Prepare(harness.clone())).await;
        }
        let mut looks = tokio::time::interval(TIME_BETWEEN_LOOKS);
        looks.tick().await;
        loop {
            tokio::select! {
                job = jobs.recv() => match job {
                    Some(job) => self.run(job).await,
                    None => return,
                },
                _ = looks.tick() => self.look_again().await,
            }
        }
    }

    async fn look_again(&self) {
        for harness in self.folders.keys() {
            self.run(Job::Prepare(harness.clone())).await;
            let owners = self.harnesses.state().key_owners();
            for owner in owners {
                self.harnesses.ask_for(Job::ReadModels {
                    harness: harness.clone(),
                    owner,
                });
            }
        }
    }

    async fn run(&self, job: Job) {
        let harness = job.harness().to_owned();
        let result = Box::pin(self.carry_out(job)).await;
        let failure = result.err().map(|error| {
            let reason = redact_secrets(&format!("{error:#}"));
            let failure = t!(NOT_PREPARED, harness = harness);
            server_log::write_failure(&failure, &reason);
            reason
        });
        self.harnesses.change(|state| {
            let progress = Progress {
                work: None,
                failure,
            };
            state.progress.insert(harness, progress)
        });
    }

    fn tell(&self, harness: &str, work: Work) {
        self.harnesses.change(|state| {
            state.progress.entry(harness.to_owned()).or_default().work = Some(work);
        });
    }

    async fn carry_out(&self, job: Job) -> anyhow::Result<()> {
        let harnesses = &self.harnesses;
        let name = job.harness().to_owned();
        let Some(definition) = harnesses.list().harnesses.get(&name) else {
            return Ok(());
        };
        let room_mb = harnesses.0.room_mb;
        if !harnesses.state().is_on(&name, definition, room_mb) {
            return Ok(());
        }
        match job {
            Job::Prepare(_) => {
                let is_installed = harnesses.state().installed.contains_key(&name);
                if is_installed {
                    self.learn_providers(&name, definition).await?;
                }
                let newest = self.newest(&name, definition).await;
                if is_installed && !self.is_too_old(&name, definition) {
                    return newest.map(drop);
                }
                self.install_if_newer(&name, definition, &newest?).await
            }
            Job::Update(_) => {
                let newest = self.newest(&name, definition).await?;
                self.install_if_newer(&name, definition, &newest).await
            }
            Job::ReadModels { owner, .. } => self.read_models(&name, &owner).await,
        }
    }

    async fn newest(&self, name: &str, definition: &HarnessDefinition) -> anyhow::Result<Release> {
        let newest = downloads::newest(&self.client, &definition.download).await?;
        let version = newest.version.clone();
        self.harnesses
            .change(|state| state.newest.insert(name.to_owned(), version));
        Ok(newest)
    }

    fn is_too_old(&self, name: &str, definition: &HarnessDefinition) -> bool {
        let state = self.harnesses.state();
        let installed = state.installed.get(name);
        let announced = installed.and_then(|installed| installed.announced());
        definition.announces_keys && announced.is_some_and(<[_]>::is_empty)
    }

    async fn learn_providers(
        &self,
        name: &str,
        definition: &HarnessDefinition,
    ) -> anyhow::Result<()> {
        let installed = self.harnesses.state().installed.get(name).cloned();
        let unknown = installed
            .filter(|installed| definition.announces_keys && installed.announced().is_none());
        let target = self
            .harnesses
            .state()
            .target_without_keys(self.harnesses.list(), name);
        let (Some(installed), Some(target)) = (unknown, target) else {
            return Ok(());
        };
        let _place = self.places.take(EVERYBODY, target.memory_mb, |_| {}).await;
        let connecting = self.starter.connect(AgentStart {
            target: &target,
            model: None,
            workspace: None,
            forms: false,
            may_change_model: true,
        });
        let connection = tokio::time::timeout(LONGEST_START, Box::pin(connecting)).await??;
        let announced = connection.announced(PROVIDERS_ANNOUNCED);
        let providers = announced.map_or_default(AnnouncedProvider::read_all);
        connection.shutdown().await;
        installed.keep_announced(providers)?;
        self.harnesses.change(|_| ());
        Ok(())
    }

    async fn install_if_newer(
        &self,
        name: &str,
        definition: &HarnessDefinition,
        newest: &Release,
    ) -> anyhow::Result<()> {
        let installed = self.harnesses.state().installed.get(name).cloned();
        if installed.is_some_and(|installed| installed.version == newest.version) {
            return Ok(());
        }
        self.install(name, definition, newest).await?;
        server_log::write_event(&t!(
            LOG_INSTALLED,
            harness = definition.name,
            version = newest.version
        ));
        Ok(())
    }

    async fn install(
        &self,
        name: &str,
        definition: &HarnessDefinition,
        release: &Release,
    ) -> anyhow::Result<()> {
        self.tell(name, Work::Downloading);
        let is_update = self.harnesses.state().installed.contains_key(name);
        self.starter.load_base_image(is_update).await?;
        let folder = self
            .folders
            .get(name)
            .ok_or_else(|| anyhow!(t!(NOT_INSTALLED, harness = name).into_owned()))?;
        let installed = folder
            .install(&self.client, release, &definition.command)
            .await?;
        let before = self
            .harnesses
            .change(|state| state.installed.insert(name.to_owned(), installed));
        if let Some(before) = before {
            before.delete_after_last_use();
            tokio::task::spawn_blocking(move || drop(before)).await?;
        }
        self.learn_providers(name, definition).await?;
        let owners = self.harnesses.state().key_owners();
        for owner in owners {
            self.harnesses.ask_for(Job::ReadModels {
                harness: name.to_owned(),
                owner,
            });
        }
        Ok(())
    }

    async fn read_models(&self, name: &str, owner: &str) -> anyhow::Result<()> {
        let harnesses = &self.harnesses;
        let target = harnesses
            .state()
            .target_to_read_models(harnesses.list(), name, owner);
        let Some(target) = target else {
            return Ok(());
        };
        self.tell(name, Work::ReadingModels);
        let _place = self.places.take(owner, target.memory_mb, |_| {}).await;
        let starting = self.starter.start(AgentStart {
            target: &target,
            model: None,
            workspace: None,
            forms: false,
            may_change_model: true,
        });
        let session = tokio::time::timeout(LONGEST_START, Box::pin(starting)).await??;
        let controls = session.controls();
        let mut models: Vec<String> = controls
            .models
            .iter()
            .map(|model| model.id.clone())
            .collect();
        models.sort_by_key(|model| controls.current_model.as_ref() != Some(model));
        session.shutdown().await;
        ensure!(
            !models.is_empty(),
            t!(NO_MODELS, harness = name).into_owned()
        );
        harnesses
            .save_models(owner, name, models)
            .await
            .map_err(|error| anyhow!(crate::localized_text(error.1)))
    }
}
