use std::any::Any;
use std::collections::BTreeMap;
use std::sync::Arc;

use acpc_protocol::orchestration::Tier;
use futures_util::future::BoxFuture;

use crate::NativeConnection;
use crate::orchestration::control::{
    SessionDelegation, SubagentControl, configure_delegation_by_text,
};
use crate::registry::{ActiveOrchestration, Harness, Registry};

pub const DIRECTORY_ELSEWHERE: &str = "/workspace";

pub type AgentsElsewhere = Arc<dyn OpensAgents>;

pub trait OpensAgents: Send + Sync {
    fn harness_id(&self) -> &str;

    fn turn_to_research(&self) -> BoxFuture<'_, Box<dyn Any + Send>>;

    fn open<'a>(
        &'a self,
        model: Option<&'a str>,
    ) -> BoxFuture<'a, anyhow::Result<NativeConnection>>;
}

pub(crate) fn registry_elsewhere(agents: &dyn OpensAgents) -> Registry {
    let harness = Harness {
        command: String::new(),
        args: Vec::new(),
        env: BTreeMap::new(),
        login: None,
        consumer_subscription: false,
        default_model: None,
    };
    Registry {
        harnesses: BTreeMap::from([(agents.harness_id().to_owned(), harness)]),
        ..Registry::default()
    }
}

pub(crate) async fn open_elsewhere(
    agents: &dyn OpensAgents,
    model: Option<&str>,
    control: SubagentControl,
    active: &ActiveOrchestration,
    tier: Tier,
) -> anyhow::Result<(NativeConnection, SessionDelegation)> {
    let connection = agents.open(model).await?;
    match configure_delegation_by_text(control, connection.capabilities(), active, tier) {
        Ok(delegation) => Ok((connection, delegation)),
        Err(error) => {
            connection.shutdown().await;
            Err(error)
        }
    }
}
