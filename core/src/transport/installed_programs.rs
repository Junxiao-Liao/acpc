use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

pub(crate) fn search_path(configured: Option<&str>) -> Option<OsString> {
    configured
        .map(OsString::from)
        .or_else(|| std::env::var_os("PATH"))
}

pub(crate) fn find_beside_node(command: &str, search_path: Option<&OsStr>) -> Option<PathBuf> {
    if Path::new(command).file_name() != Some(OsStr::new(command)) {
        return None;
    }
    let current_folder = std::env::current_dir().ok()?;
    let node = which::which_in("node", search_path, current_folder).ok()?;
    let real_node = std::fs::canonicalize(node).ok()?;
    let folder = real_node.parent()?;
    which::which_in(command, Some(folder), folder).ok()
}

pub(crate) fn program_to_start(
    command: &str,
    configured_path: Option<&str>,
    working_folder: &Path,
) -> PathBuf {
    let search_path = search_path(configured_path);
    match which::which_in(command, search_path.as_ref(), working_folder) {
        Ok(_) => None,
        Err(_) => find_beside_node(command, search_path.as_deref()),
    }
    .unwrap_or_else(|| PathBuf::from(command))
}
