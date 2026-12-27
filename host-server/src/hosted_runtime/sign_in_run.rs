use std::collections::BTreeMap;
use std::process::Stdio;

use acpc_core::harness_login::HarnessLoginAttempt;

use super::agent_starter::{AgentStart, AgentStarter};
use super::command::ContainerCommands;
use super::target::Target;

pub(crate) struct SignInRun {
    pub attempt: HarnessLoginAttempt,
    container: ContainerCommands,
}

impl SignInRun {
    pub(crate) fn start(starter: &AgentStarter, target: &Target) -> anyhow::Result<Self> {
        let container = starter.container(AgentStart {
            target,
            model: None,
            workspace: None,
            forms: false,
            may_change_model: false,
        })?;
        let command = container.launch(&container.prepared_launch());
        Ok(Self {
            attempt: HarnessLoginAttempt::run(command, Stdio::piped())?,
            container,
        })
    }

    pub(crate) async fn end(self, files: &[String]) -> BTreeMap<String, Vec<u8>> {
        let files = self.container.home_files(files);
        self.container.remove().await;
        files
    }
}
