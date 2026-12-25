use std::path::Path;

use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::diagnostics::StderrCapture;
use crate::registry::Harness;
use stdio::connect_stdio;

pub use stdio::connect_process;

mod process_tree;
mod stdio;

pub(crate) const CHANNEL_CAPACITY: usize = 64;
pub(crate) const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

pub struct WireTransport {
    pub outgoing: mpsc::Sender<Value>,
    pub incoming: mpsc::Receiver<anyhow::Result<Value>>,
    pub stderr: StderrCapture,
    pub(crate) shutdown: JoinHandle<()>,
}

pub async fn connect(harness: &Harness, local_cwd: &Path) -> anyhow::Result<WireTransport> {
    connect_stdio(&harness.command, &harness.args, &harness.env, local_cwd)
}
