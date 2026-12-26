use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use tokio::sync::{Mutex, Notify, RwLock, watch};
use tokio_util::sync::CancellationToken;

use super::waiting_changes::WaitingChanges;

#[derive(Default)]
pub(crate) struct Admission {
    pub closed: bool,
    pub switching: bool,
    pub waiting_changes: WaitingChanges,
}

#[derive(Clone)]
pub(crate) struct Shared {
    pub admission: Arc<Mutex<Admission>>,
    pub notify: Arc<Notify>,
    pub cancellation: CancellationToken,
    pub controls: Arc<RwLock<SessionControls>>,
    pub desired_mode: Arc<Mutex<Option<String>>>,
    pub desired_mode_pending: Arc<Mutex<bool>>,
    pub failure: watch::Sender<Option<String>>,
}
