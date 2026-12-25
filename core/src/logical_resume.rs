use std::path::Path;

use anyhow::ensure;
use rust_i18n::t;

use crate::local_events::StoredBinding;
use crate::orchestration::open_lead_connection;
use crate::registry::{ActiveOrchestration, Harness};
use crate::session::Session;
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
    let (connection, delegation) =
        open_lead_connection(harness, local_cwd, orchestration, forms).await?;
    connection
        .resume_session(&binding.cwd, &binding.native_session_id, delegation)
        .await
}
