use std::path::Path;

use anyhow::ensure;
use rust_i18n::t;

use crate::local_events::StoredBinding;
use crate::native_connection::NativeConnection;
use crate::orchestration::{OrchestrationTier, open_delegated_connection};
use crate::peer::Peer;
use crate::registry::{ActiveOrchestration, Harness};
use crate::session::Session;
use crate::transport::connect;
use crate::strings::logical_resume::WORKSPACE_BINDING_MISMATCH;


pub async fn resume_logical_session(
    harness: &Harness,
    local_cwd: &Path,
    binding: &StoredBinding,
    forms: bool,
    orchestration: Option<&ActiveOrchestration>,
) -> anyhow::Result<Session> {
    ensure!(
        harness.wire_cwd(local_cwd)? == binding.cwd,
        t!(WORKSPACE_BINDING_MISMATCH).to_string()
    );
    let (connection, delegation) = match orchestration {
        Some(active) => {
            let (connection, delegation) = open_delegated_connection(
                harness,
                local_cwd,
                active,
                OrchestrationTier::Lead,
                forms,
            )
            .await?;
            (connection, Some(delegation))
        }
        None => {
            let transport = connect(harness, local_cwd).await?;
            (
                NativeConnection::open_with_forms(Peer::new(transport), forms).await?,
                None,
            )
        }
    };

    match delegation {
        Some(delegation) => {
            connection
                .resume_session_with_delegation(
                    &binding.cwd,
                    &binding.native_session_id,
                    delegation,
                )
                .await
        }
        None => {
            connection
                .resume_session(&binding.cwd, &binding.native_session_id)
                .await
        }
    }
}
