use std::path::Path;

use crate::orchestration::answer::redact_text;
use crate::orchestration::control::{
    SessionDelegation, SubagentControl, configure_session_delegation,
};
use crate::orchestration::ipc_bridge::inject_harness_env;
use crate::orchestration::policy::OrchestrationTier;
use crate::registry::{ActiveOrchestration, Harness};
use crate::{NativeConnection, Peer, connect};

pub async fn open_delegated_connection(
    harness: &Harness,
    local_cwd: &Path,
    active: &ActiveOrchestration,
    tier: OrchestrationTier,
    forms: bool,
    resumed: bool,
) -> anyhow::Result<(NativeConnection, SessionDelegation)> {
    let control = SubagentControl::new(resumed);
    let redaction_control = control.clone();
    let result = open_inner(control, harness, local_cwd, active, tier, forms, resumed).await;
    result.map_err(|error| {
        let secrets = vec![
            redaction_control.token().to_owned(),
            redaction_control.endpoint().location.clone(),
        ];
        anyhow::anyhow!(redact_text(&format!("{error:#}"), &secrets))
    })
}

async fn open_inner(
    control: SubagentControl,
    harness: &Harness,
    local_cwd: &Path,
    active: &ActiveOrchestration,
    tier: OrchestrationTier,
    forms: bool,
    _resumed: bool,
) -> anyhow::Result<(NativeConnection, SessionDelegation)> {
    let ipc_injected = tier != OrchestrationTier::Worker && control.start_ipc().await.is_ok();
    let mut stripped = harness.clone();
    stripped
        .env
        .remove(crate::orchestration::ipc_bridge::TOKEN_ENV);
    stripped
        .env
        .remove(crate::orchestration::ipc_bridge::SOCKET_ENV);
    let injected = if tier != OrchestrationTier::Worker && ipc_injected {
        inject_harness_env(
            &stripped,
            &control.endpoint(),
            control.token(),
            control.shim().as_ref(),
        )
    } else {
        stripped
    };
    let transport = connect(&injected, local_cwd).await?;
    let connection = NativeConnection::open_with_forms(Peer::new(transport), forms).await?;
    let delegation = match configure_session_delegation(
        control,
        connection.capabilities(),
        connection.version(),
        active,
        tier,
        ipc_injected,
    )
    .await
    {
        Ok(delegation) => delegation,
        Err(error) => {
            connection.shutdown().await;
            return Err(error);
        }
    };
    Ok((connection, delegation))
}

pub async fn invoke_subagent_once(
    endpoint: &str,
    invocation: &crate::orchestration::control::WorkerInvocation,
) -> anyhow::Result<String> {
    crate::orchestration::ipc_bridge::invoke_once(endpoint, invocation).await
}
