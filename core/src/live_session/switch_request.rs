use std::path::PathBuf;
use std::sync::Arc;

use tokio::sync::oneshot;

use crate::registry::Registry;

pub(super) struct SwitchRequest {
    pub registry: Arc<Registry>,
    pub cwd: PathBuf,
    pub target: String,
    pub reply: oneshot::Sender<anyhow::Result<()>>,
}
