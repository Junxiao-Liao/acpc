use std::sync::Arc;

use acpc_protocol::capabilities::SessionControls;
use tokio::sync::{Mutex, Notify, RwLock, watch};
use tokio_util::sync::CancellationToken;

pub(crate) struct Admission {
    pub closed: bool,
    pub switching: bool,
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
