use std::path::PathBuf;

use acpc_core::ActiveOrchestration;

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
    pub(crate) fn tier_harness(&self, tier: acpc_protocol::orchestration::Tier) -> Option<String> {
        match tier {
            acpc_protocol::orchestration::Tier::Lead => Some(self.current_harness.clone()),
            acpc_protocol::orchestration::Tier::Middle => self
                .orchestration
                .as_ref()
                .and_then(|active| active.middle.clone()),
            acpc_protocol::orchestration::Tier::Worker => self
                .orchestration
                .as_ref()
                .map(|active| active.worker.clone()),
        }
    }
}
