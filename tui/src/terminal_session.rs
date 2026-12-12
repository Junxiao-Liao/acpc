use std::path::PathBuf;

use acpc_core::ActiveOrchestration;

pub struct TerminalSessionContext {
    pub local_cwd: PathBuf,
    pub current_harness: String,
    pub orchestration: Option<ActiveOrchestration>,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
}
