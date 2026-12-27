use std::any::Any;
use std::sync::Arc;

use acpc_core::NativeConnection;
use acpc_core::orchestration::{AgentsElsewhere, OpensAgents};
use futures_util::FutureExt;
use futures_util::future::BoxFuture;
use tokio::sync::Semaphore;

use super::agent_starter::{AgentStart, AgentStarter};
use super::target::Target;

pub(super) struct ResearchAgents {
    pub harness: String,
    pub target: Target,
    pub starter: AgentStarter,
    pub one_at_a_time: Option<Arc<Semaphore>>,
}

impl ResearchAgents {
    pub(super) fn shared(self) -> AgentsElsewhere {
        Arc::new(self)
    }
}

impl OpensAgents for ResearchAgents {
    fn harness_id(&self) -> &str {
        &self.harness
    }

    fn turn_to_research(&self) -> BoxFuture<'_, Box<dyn Any + Send>> {
        let one_at_a_time = self.one_at_a_time.clone();
        async move {
            let turn = match one_at_a_time {
                Some(one_at_a_time) => one_at_a_time.acquire_owned().await.ok(),
                None => None,
            };
            Box::new(turn) as Box<dyn Any + Send>
        }
        .boxed()
    }

    fn open<'a>(
        &'a self,
        model: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<NativeConnection>> {
        self.starter
            .connect(AgentStart {
                target: &self.target,
                model,
                workspace: None,
                forms: false,
                may_change_model: false,
            })
            .boxed()
    }
}
