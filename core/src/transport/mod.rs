use tokio::sync::mpsc;
use tokio::task::JoinHandle;

use crate::diagnostics::StderrCapture;
use crate::native_delegation::NativeDelegation;

pub use https_client::build_https_client;
pub use incoming_lines::IncomingLine;
pub(crate) use incoming_lines::{LargeMessage, start_of};
pub use stdio::connect_process;
pub(crate) use stdio::connect_stdio;

mod https_client;
mod incoming_lines;
pub(crate) mod installed_programs;
mod process_tree;
mod stdio;

pub(crate) const CHANNEL_CAPACITY: usize = 64;

pub struct WireTransport {
    pub outgoing: mpsc::Sender<String>,
    pub incoming: mpsc::Receiver<anyhow::Result<IncomingLine>>,
    pub stderr: StderrCapture,
    pub native_delegation: NativeDelegation,
    pub(crate) shutdown: JoinHandle<()>,
}
