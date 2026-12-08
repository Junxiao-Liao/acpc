use std::path::Path;

use anyhow::ensure;

use crate::local_events::StoredBinding;
use crate::native_connection::NativeConnection;
use crate::peer::Peer;
use crate::registry::Harness;
use crate::session::Session;
use crate::transport::connect;

pub async fn resume_logical_session(
    harness: &Harness,
    local_cwd: &Path,
    binding: &StoredBinding,
    forms: bool,
) -> anyhow::Result<Session> {
    ensure!(
        harness.wire_cwd(local_cwd)? == binding.cwd,
        "registered harness workspace does not match stored binding"
    );
    NativeConnection::open_with_forms(Peer::new(connect(harness, local_cwd).await?), forms)
        .await?
        .resume_session(&binding.cwd, &binding.native_session_id)
        .await
}
