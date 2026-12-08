use std::path::Path;

pub struct TerminalSessionContext<'a> {
    pub registry_path: &'a Path,
    pub local_cwd: &'a Path,
    pub current_harness: &'a mut String,
    pub current_is_local: bool,
}
