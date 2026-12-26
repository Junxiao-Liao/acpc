use acpc_protocol::orchestration::Tier;
use std::path::Path;

use crate::NativeConnection;
use crate::driver_error::enrich_driver_error;
use crate::orchestration::answer::redact_text;
use crate::orchestration::control::{
    SessionDelegation, SubagentControl, configure_session_delegation,
};
use crate::orchestration::ipc_shim::inject_harness_env;
use crate::registry::{ActiveOrchestration, Harness, Registry};
use crate::session::AdditionalDirectories;

pub(crate) async fn open_delegated_connection(
    harness: &Harness,
    local_cwd: &Path,
    active: &ActiveOrchestration,
    tier: Tier,
    forms: bool,
) -> anyhow::Result<(NativeConnection, SessionDelegation)> {
    open_connection_with_control(
        SubagentControl::new(),
        harness,
        local_cwd,
        active,
        tier,
        forms,
    )
    .await
}

pub(crate) async fn open_connection_with_control(
    control: SubagentControl,
    harness: &Harness,
    local_cwd: &Path,
    active: &ActiveOrchestration,
    tier: Tier,
    forms: bool,
) -> anyhow::Result<(NativeConnection, SessionDelegation)> {
    let redaction_control = control.clone();
    let result = open_inner(control, harness, local_cwd, active, tier, forms).await;
    result.map_err(|error| {
        let secrets = vec![
            redaction_control.token().to_owned(),
            redaction_control.endpoint().location,
        ];
        let detail = redact_text(&format!("{error:#}"), &secrets);
        enrich_driver_error(&error, detail.clone()).unwrap_or_else(|| anyhow::anyhow!(detail))
    })
}

async fn open_inner(
    control: SubagentControl,
    harness: &Harness,
    local_cwd: &Path,
    active: &ActiveOrchestration,
    tier: Tier,
    forms: bool,
) -> anyhow::Result<(NativeConnection, SessionDelegation)> {
    let mut stripped = harness.clone();
    stripped
        .env
        .remove(crate::orchestration::ipc_bridge::TOKEN_ENV);
    stripped
        .env
        .remove(crate::orchestration::ipc_bridge::SOCKET_ENV);
    let connection = NativeConnection::launch(&stripped, local_cwd, forms).await?;
    let delegation = match configure_session_delegation(
        control.clone(),
        connection.capabilities(),
        connection.version(),
        active,
        tier,
    )
    .await
    {
        Ok(delegation) => delegation,
        Err(error) => {
            connection.shutdown().await;
            return Err(error);
        }
    };
    if delegation.channel != crate::orchestration::policy::DelegationChannel::Ipc {
        return Ok((connection, delegation));
    }
    connection.shutdown().await;
    let injected = inject_harness_env(
        &stripped,
        &control.endpoint(),
        control.token(),
        control.shim().as_ref(),
    );
    let connection = NativeConnection::launch(&injected, local_cwd, forms).await?;
    Ok((connection, delegation))
}

pub(crate) async fn describe_subagent_server(endpoint: &str) -> anyhow::Result<String> {
    crate::orchestration::ipc_bridge::describe_server(endpoint).await
}

pub async fn open_lead_connection(
    registry: &Registry,
    harness: &Harness,
    local_cwd: &Path,
    orchestration: Option<&ActiveOrchestration>,
    forms: bool,
) -> anyhow::Result<(NativeConnection, Option<SessionDelegation>)> {
    let (connection, delegation) = match orchestration {
        None => {
            let connection = NativeConnection::launch(harness, local_cwd, forms).await?;
            (connection, None)
        }
        Some(active) => {
            let (connection, delegation) =
                open_delegated_connection(harness, local_cwd, active, Tier::Lead, forms).await?;
            (connection, Some(delegation))
        }
    };
    let directories = AdditionalDirectories::of(registry, local_cwd).await;
    Ok((
        connection.with_additional_directories(directories),
        delegation,
    ))
}

pub(crate) async fn describe_subagent_tools(endpoint: &str) -> anyhow::Result<serde_json::Value> {
    crate::orchestration::ipc_bridge::describe_tools(endpoint).await
}

pub(crate) async fn invoke_subagent_once(
    endpoint: &str,
    invocation: &crate::orchestration::control::WorkerInvocation,
) -> anyhow::Result<String> {
    crate::orchestration::ipc_bridge::invoke_once(endpoint, invocation).await
}
