use std::future::Future;
use std::sync::{Arc, OnceLock};

use rust_i18n::t;
use tokio_util::sync::CancellationToken;

use super::TurnEnd;
use crate::cloud_catalog::strings::{HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN, HOSTED_CHAT_TURN_SILENT};

#[derive(Clone, Copy)]
pub(crate) enum StopReason {
    Person,
    HostStop,
    Silence,
}

#[derive(Clone, Default)]
pub(crate) struct TurnStop {
    token: CancellationToken,
    reason: Arc<OnceLock<StopReason>>,
}

impl TurnStop {
    pub(crate) fn request(&self, reason: StopReason) {
        if self.reason.set(reason).is_ok() {
            self.token.cancel();
        }
    }

    pub(crate) fn host_stops(&self) -> bool {
        matches!(self.reason.get(), Some(StopReason::HostStop))
    }

    pub(crate) fn token(&self) -> CancellationToken {
        self.token.clone()
    }

    pub(crate) fn end(&self) -> Option<TurnEnd> {
        self.reason.get().map(|reason| match reason {
            StopReason::Person => TurnEnd::Cancelled,
            StopReason::HostStop => {
                TurnEnd::Failed(t!(HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN).into_owned())
            }
            StopReason::Silence => TurnEnd::Failed(t!(HOSTED_CHAT_TURN_SILENT).into_owned()),
        })
    }

    pub(crate) async fn or_done<T>(&self, work: impl Future<Output = T>) -> Result<T, TurnEnd> {
        tokio::select! {
            biased;
            () = self.token.cancelled() => Err(self.end().unwrap_or(TurnEnd::Cancelled)),
            done = work => Ok(done),
        }
    }
}
