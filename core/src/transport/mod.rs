use serde_json::Value;
use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::diagnostics::StderrCapture;
use crate::native_delegation::NativeDelegation;

pub use stdio::connect_process;
pub(crate) use stdio::connect_stdio;

mod process_tree;
mod stdio;

pub(crate) const CHANNEL_CAPACITY: usize = 64;
pub(crate) const MAX_FRAME_BYTES: usize = 8 * 1024 * 1024;

pub struct WireTransport {
    pub outgoing: mpsc::Sender<Value>,
    pub incoming: mpsc::Receiver<anyhow::Result<Value>>,
    pub stderr: StderrCapture,
    pub native_delegation: NativeDelegation,
    pub(crate) shutdown: JoinHandle<()>,
}
