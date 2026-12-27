use std::future::Future;
use std::path::PathBuf;
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use rust_i18n::t;
use tokio_util::task::AbortOnDropHandle;

use super::disk::Disk;
use super::strings::{AGENT_OVER_LIMIT, DISK_FULL};
use super::{BYTES_PER_MB, used};

const TIME_BETWEEN_LOOKS: Duration = Duration::from_secs(2);

pub(crate) struct WatchedFolder {
    pub folder: PathBuf,
    pub most_bytes: u64,
}

impl WatchedFolder {
    async fn why_too_large(&self) -> Option<String> {
        if Disk::of(&self.folder).left() == 0 {
            return Some(t!(DISK_FULL).into_owned());
        }
        let bytes = used::space_of(self.folder.clone()).await;
        (bytes > self.most_bytes)
            .then(|| t!(AGENT_OVER_LIMIT, limit = self.most_bytes / BYTES_PER_MB).into_owned())
    }
}

#[derive(Clone)]
pub(crate) struct SizeWatch {
    reason: Arc<OnceLock<String>>,
    _looking: Arc<AbortOnDropHandle<()>>,
}

impl SizeWatch {
    pub(crate) fn start(
        folders: Vec<WatchedFolder>,
        stop: impl Future<Output = ()> + Send + 'static,
    ) -> Self {
        let reason = Arc::new(OnceLock::new());
        let found = Arc::clone(&reason);
        let looking = tokio::spawn(async move {
            loop {
                tokio::time::sleep(TIME_BETWEEN_LOOKS).await;
                for folder in &folders {
                    if let Some(reason) = folder.why_too_large().await {
                        let _ = found.set(reason);
                        stop.await;
                        return;
                    }
                }
            }
        });
        Self {
            reason,
            _looking: Arc::new(AbortOnDropHandle::new(looking)),
        }
    }

    pub(crate) fn reason(&self) -> Option<String> {
        self.reason.get().cloned()
    }
}
