use std::sync::{Arc, OnceLock};

use tokio_util::sync::{CancellationToken, WaitForCancellationFuture};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CancellationOrigin {
    SessionShutdown,
    ExplicitTurnCancel,
    SteeringFallbackInterrupt,
    DeliveryOrStorageError,
    TimeoutOrWatchdog,
    ReviewEscalationStalled,
    ExplicitSubagentCancel,
    ParentTurnEnded,
}

#[derive(Default)]
struct RecordedOrigin {
    own: OnceLock<CancellationOrigin>,
    parent: Option<Arc<Self>>,
}

impl RecordedOrigin {
    fn find(&self) -> Option<CancellationOrigin> {
        self.own
            .get()
            .copied()
            .or_else(|| self.parent.as_ref().and_then(|parent| parent.find()))
    }
}

#[derive(Clone, Default)]
pub struct Cancellation {
    token: CancellationToken,
    origin: Arc<RecordedOrigin>,
}

impl From<CancellationToken> for Cancellation {
    fn from(token: CancellationToken) -> Self {
        Self {
            token,
            origin: Arc::default(),
        }
    }
}

impl Cancellation {
    pub fn child(&self) -> Self {
        Self {
            token: self.token.child_token(),
            origin: Arc::new(RecordedOrigin {
                own: OnceLock::new(),
                parent: Some(Arc::clone(&self.origin)),
            }),
        }
    }

    pub fn child_token(&self) -> CancellationToken {
        self.token.child_token()
    }

    pub fn cancel(&self, origin: CancellationOrigin) {
        if !self.token.is_cancelled() {
            let _ = self.origin.own.set(origin);
        }
        self.token.cancel();
    }

    pub fn is_cancelled(&self) -> bool {
        self.token.is_cancelled()
    }

    pub fn cancelled(&self) -> WaitForCancellationFuture<'_> {
        self.token.cancelled()
    }

    pub fn origin(&self) -> CancellationOrigin {
        self.origin
            .find()
            .unwrap_or(CancellationOrigin::ExplicitTurnCancel)
    }
}
