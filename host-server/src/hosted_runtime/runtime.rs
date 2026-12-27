use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use acpc_core::Session;
use uuid::Uuid;

use super::agent_folder;
use super::agent_places::{AgentPlaces, memory_for_agents_mb};
use super::agent_starter::{AgentStart, AgentStarter};
use super::config;
use super::target::{Offers, Target};
use super::workspace::{self, WorkspaceLease};
use crate::ApiError;
use crate::harnesses::{Harnesses, StoredSettings};

const TIME_BETWEEN_ORPHAN_CHECKS: Duration = Duration::from_secs(10 * 60);

#[derive(Clone)]
pub(crate) struct HostedRuntime {
    starter: AgentStarter,
    places: AgentPlaces,
    harnesses: Harnesses,
}

impl HostedRuntime {
    pub(crate) async fn open(path: &Path, stored: Option<StoredSettings>) -> anyhow::Result<Self> {
        let starter = open_starter(path).await?;
        workspace::remove_cidfiles(&starter.settings().workspaces()).await;
        tokio::spawn(remove_orphans_regularly(starter.clone()));
        let memory_mb = starter
            .settings()
            .agents_memory_mb
            .unwrap_or_else(memory_for_agents_mb);
        let places = AgentPlaces::new(memory_mb);
        let harnesses = Harnesses::open(starter.clone(), places.clone(), memory_mb, stored).await?;
        Ok(Self {
            starter,
            places,
            harnesses,
        })
    }

    pub(crate) fn places(&self) -> &AgentPlaces {
        &self.places
    }

    pub(crate) fn harnesses(&self) -> &Harnesses {
        &self.harnesses
    }

    pub(crate) fn offers_for(&self, person: &str) -> Arc<Offers> {
        self.harnesses.offers_for(person)
    }

    pub(crate) async fn start(&self, start: AgentStart<'_>) -> anyhow::Result<Session> {
        Box::pin(self.starter.start(start)).await
    }

    pub(crate) async fn sweep_workspace_orphans(&self, active: &std::collections::HashSet<Uuid>) {
        workspace::sweep_orphans(&self.starter.settings().workspaces(), active).await;
    }

    pub(crate) async fn acquire_workspace(&self, chat: Uuid) -> Result<WorkspaceLease, ApiError> {
        workspace::acquire(self.starter.settings().workspaces(), chat).await
    }
}

async fn open_starter(path: &Path) -> anyhow::Result<AgentStarter> {
    let settings = config::read(path).await?;
    settings.harness_list().await?;
    let starter = AgentStarter::new(settings)?;
    starter.podman().require_rootless().await?;
    remove_orphans(&starter).await;
    Ok(starter)
}

pub async fn check(path: &Path) -> anyhow::Result<()> {
    let starter = open_starter(path).await?;
    let own: Vec<Target> = starter.settings().own_harnesses.values().cloned().collect();
    if own.is_empty() {
        return starter.load_base_image(false).await;
    }
    for target in &own {
        let start = AgentStart {
            target,
            model: None,
            workspace: None,
            forms: false,
            may_change_model: false,
        };
        Box::pin(starter.start(start)).await?.shutdown().await;
    }
    Ok(())
}

async fn remove_orphans(starter: &AgentStarter) {
    starter.podman().remove_orphans().await;
    let temporary = starter.settings().temporary();
    let _ = tokio::task::spawn_blocking(move || agent_folder::remove_left_over(&temporary)).await;
}

async fn remove_orphans_regularly(starter: AgentStarter) {
    loop {
        tokio::time::sleep(TIME_BETWEEN_ORPHAN_CHECKS).await;
        remove_orphans(&starter).await;
    }
}
