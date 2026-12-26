use std::time::Instant;

use tokio_util::sync::CancellationToken;

#[derive(Clone, PartialEq, Eq)]
pub(crate) enum PendingOpKind {
    LoadingSetup,
    SyncingRegistry,
    ProbingHarness(String),
    TryingAndSavingHarness,
    SavingHarness,
    DeletingHarness,
    SavingTiers,
    ApplyingFusion,
    ConnectingSession,
    ResumingSession,
    SwitchingHarness,
}

impl PendingOpKind {
    pub(crate) fn uses_scoped_indicator(&self) -> bool {
        matches!(
            self,
            Self::LoadingSetup
                | Self::SyncingRegistry
                | Self::ProbingHarness(_)
                | Self::TryingAndSavingHarness
                | Self::SavingHarness
                | Self::SavingTiers
        )
    }

    pub(crate) fn saves_settings(&self) -> bool {
        self.saves_harness() || matches!(self, Self::SavingTiers | Self::ApplyingFusion)
    }

    pub(crate) fn saves_harness(&self) -> bool {
        matches!(self, Self::TryingAndSavingHarness | Self::SavingHarness)
    }

    pub(crate) fn can_be_cancelled(&self) -> bool {
        !matches!(
            self,
            Self::LoadingSetup | Self::SavingHarness | Self::DeletingHarness | Self::SavingTiers
        )
    }

    pub(crate) fn blocks_launch(&self) -> bool {
        matches!(self, Self::ConnectingSession | Self::ResumingSession)
    }

    pub(crate) fn changes_live_session(&self) -> bool {
        matches!(self, Self::ApplyingFusion | Self::SwitchingHarness)
    }
}

pub(crate) struct PendingOp {
    pub id: u64,
    pub kind: PendingOpKind,
    pub label: String,
    pub started_at: Instant,
    pub cancel: CancellationToken,
}
