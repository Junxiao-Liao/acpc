use std::path::PathBuf;

use acpc_core::{ActiveOrchestration, TierCandidate};
use acpc_protocol::orchestration::Tier;

pub(crate) struct TerminalSessionContext {
    pub local_cwd: PathBuf,
    pub current_harness: String,
    pub orchestration: Option<ActiveOrchestration>,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
    pub workers: crate::orchestration_output::PlainWorkerTracker,
    pub detail_full: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub headless_posture: acpc_core::approvals::HeadlessPosture,
}

impl TerminalSessionContext {
    pub(crate) fn sole_candidate(&self, tier: Tier) -> anyhow::Result<Option<TierCandidate>> {
        if tier == Tier::Lead {
            return Ok(Some(TierCandidate::new(self.current_harness.clone())));
        }
        match self.orchestration.as_ref() {
            Some(active) => Ok(active.sole_candidate(tier)?.cloned()),
            None => Ok(None),
        }
    }

    pub(crate) fn adopt_candidate(&mut self, tier: Tier, candidate: TierCandidate) {
        if let Some(active) = self.orchestration.as_mut() {
            active.replace_sole_candidate(tier, candidate);
        }
    }
}
