use std::path::Path;
use std::sync::Arc;

use acpc_core::registry_file::RegistrySource;

pub struct TerminalSessionContext<'a> {
    pub registry: &'a Arc<RegistrySource>,
    pub local_cwd: &'a Path,
    pub current_harness: &'a mut String,
    pub current_is_local: bool,
    pub plain: bool,
    pub bridge_host: Option<String>,
    pub bridge_token: Option<String>,
}
