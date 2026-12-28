use std::sync::Arc;

use acpc_core::private_fs::write_private_file;
use acpc_core::transport::WireTransport;
use acpc_core::{NativeConnection, NewSession, Session, connect_process};
use anyhow::Context;
use rust_i18n::t;

use super::agent_folder::AgentFolder;
use super::command::ContainerCommands;
use super::config::AgentSettings;
use super::podman::Podman;
use super::strings::{ACP_INITIALIZATION_FAILED, ACP_SESSION_FAILED, LAUNCH_FAILED};
use super::target::{Offers, Target};
use super::workspace::WorkspaceLease;
use crate::agent_gateway::Gateway;
use crate::server_space::{Room, ServerSpace};

const BASE_IMAGE_NOTE: &str = "base-image";

#[derive(Clone)]
pub(crate) struct AgentStarter {
    settings: Arc<AgentSettings>,
    podman: Podman,
    gateway: Arc<Gateway>,
    space: Option<ServerSpace>,
}

#[derive(Clone, Copy)]
pub(crate) struct AgentStart<'a> {
    pub target: &'a Target,
    pub model: Option<&'a str>,
    pub workspace: Option<(&'a WorkspaceLease, &'a Room)>,
    pub forms: bool,
    pub may_change_model: bool,
}

impl<'a> AgentStart<'a> {
    pub(crate) fn free_choice(offers: &'a Offers) -> Option<(&'a str, Self)> {
        let (harness, target) = offers.target(None)?;
        let model = Some(target.default_model.as_str()).filter(|model| !model.is_empty());
        let start = Self {
            target,
            model,
            workspace: None,
            forms: true,
            may_change_model: true,
        };
        Some((harness, start))
    }

    pub(crate) fn with_model(target: &'a Target, model: &'a str) -> Self {
        Self {
            target,
            model: Some(model),
            workspace: None,
            forms: false,
            may_change_model: false,
        }
    }
}

impl AgentStarter {
    pub(super) fn new(settings: AgentSettings, space: Option<ServerSpace>) -> anyhow::Result<Self> {
        Ok(Self {
            podman: Podman::at(settings.podman.clone()),
            settings: Arc::new(settings),
            gateway: Arc::new(Gateway::new()?),
            space,
        })
    }

    pub(crate) fn settings(&self) -> &AgentSettings {
        &self.settings
    }

    pub(super) fn podman(&self) -> &Podman {
        &self.podman
    }

    pub(crate) async fn load_base_image(&self, even_if_present: bool) -> anyhow::Result<()> {
        let image = &self.settings.base_image;
        if even_if_present || !self.podman.has_image(image).await {
            self.podman.load_newest_image(image).await?;
        }
        self.remove_earlier_base_image().await
    }

    async fn remove_earlier_base_image(&self) -> anyhow::Result<()> {
        let image = &self.settings.base_image;
        let note = self.settings.folder.join(BASE_IMAGE_NOTE);
        let earlier = tokio::fs::read_to_string(&note).await.unwrap_or_default();
        if earlier == *image {
            return Ok(());
        }
        if !earlier.is_empty() {
            self.podman.remove_image(&earlier).await;
        }
        write_private_file(&note, image.as_bytes())?;
        Ok(())
    }

    pub(super) fn container(&self, start: AgentStart<'_>) -> anyhow::Result<ContainerCommands> {
        let mut target = start.target.clone();
        if target.installed.is_some() {
            target.image.clone_from(&self.settings.base_image);
        }
        let key_model = start.model.filter(|_| !start.may_change_model);
        let home_files = target.home_files_for(key_model);
        let folder = AgentFolder::create(&self.settings.temporary(), &home_files)?;
        let commands = ContainerCommands::new(self.podman.clone(), target, key_model, folder);
        let commands = match start.workspace {
            Some((lease, room)) => commands.with_workspace(lease, room),
            None => commands,
        };
        let commands = match &self.space {
            Some(space) => commands.watched(space.limits().chat_mb),
            None => commands,
        };
        let pass = commands.pass()?;
        let door = self.gateway.open_door(pass.rules)?;
        commands.behind(door, pass.variables)
    }

    pub(crate) async fn connect(&self, start: AgentStart<'_>) -> anyhow::Result<NativeConnection> {
        Box::pin(NativeConnection::open(
            container_transport(self.container(start)?)?,
            start.forms,
        ))
        .await
        .with_context(|| t!(ACP_INITIALIZATION_FAILED).into_owned())
    }

    pub(crate) async fn start(&self, start: AgentStart<'_>) -> anyhow::Result<Session> {
        let mut session = Box::pin(self.connect(start))
            .await?
            .new_session(NewSession::in_directory("/workspace"))
            .await
            .with_context(|| t!(ACP_SESSION_FAILED).into_owned())?;
        if start.may_change_model
            && !start.target.models.is_empty()
            && start.target.installed.is_some()
        {
            session.offer_only(start.target.models.keys().cloned().collect());
        }
        if let Some(model) = start.model
            && let Err(error) = session.set_model(model).await
        {
            session.shutdown().await;
            return Err(error);
        }
        Ok(session)
    }
}

fn container_transport(commands: ContainerCommands) -> anyhow::Result<WireTransport> {
    let launch = commands.prepared_launch();
    let mut transport = connect_process(
        commands.launch(&launch),
        commands.cause_of_loss(),
        commands.remove(),
    )
    .with_context(|| t!(LAUNCH_FAILED).into_owned())?;
    transport.native_delegation = launch.native_delegation;
    Ok(transport)
}
