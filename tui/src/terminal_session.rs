use std::path::Path;

use acpc_core::registry_file::RegistrySource;

pub struct TerminalSessionContext<'a> {
    pub registry: &'a RegistrySource,
    pub local_cwd: &'a Path,
    pub current_harness: &'a mut String,
    pub current_is_local: bool,
}
