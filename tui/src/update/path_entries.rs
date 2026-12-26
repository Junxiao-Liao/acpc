#[cfg(unix)]
use std::fs;
use std::path::{Path, PathBuf};

use rust_i18n::t;

use crate::cli::terminal_output::write_stdout_line;
use crate::strings::cli;

#[cfg(unix)]
pub(crate) fn print_removed_path_entries(
    removed_paths: &[PathBuf],
    _install_dir: &Path,
) -> std::io::Result<()> {
    for profile in removed_paths {
        write_stdout_line(t!(
            cli::UNINSTALL_PATH_ENTRY_REMOVED,
            path = profile.display()
        ))?;
    }
    Ok(())
}

#[cfg(windows)]
pub(crate) fn print_removed_path_entries(
    removed_paths: &[PathBuf],
    install_dir: &Path,
) -> std::io::Result<()> {
    if !removed_paths.is_empty() {
        write_stdout_line(t!(
            cli::UNINSTALL_USER_PATH_REMOVED,
            path = install_dir.display()
        ))?;
    }
    Ok(())
}

#[cfg(unix)]
pub(crate) fn remove_path_entries(install_dir: &Path) -> Vec<PathBuf> {
    let mut removed_profiles = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return removed_profiles;
    };
    let Some(dir_str) = install_dir.to_str() else {
        return removed_profiles;
    };
    let canonical_install =
        dunce::canonicalize(install_dir).unwrap_or_else(|_| install_dir.to_path_buf());
    let exact_line = format!("export PATH=\"{dir_str}:$PATH\"");
    let refers_to_install = |line: &str| {
        let trimmed = line.trim();
        if trimmed == exact_line {
            return true;
        }
        let Some(dir) = trimmed
            .strip_prefix("export PATH=\"")
            .and_then(|rest| rest.strip_suffix(":$PATH\""))
        else {
            return false;
        };
        dunce::canonicalize(dir).is_ok_and(|resolved| resolved == canonical_install)
    };
    for name in [".zshrc", ".bashrc", ".profile"] {
        let profile = home.join(name);
        let Ok(content) = fs::read_to_string(&profile) else {
            continue;
        };
        if !content.lines().any(&refers_to_install) {
            continue;
        }
        let filtered: Vec<&str> = content
            .lines()
            .filter(|line| !refers_to_install(line))
            .collect();
        let mut updated = filtered.join("\n");
        if content.ends_with('\n') && !updated.is_empty() {
            updated.push('\n');
        }
        if fs::write(&profile, updated).is_ok() {
            removed_profiles.push(profile);
        }
    }
    removed_profiles
}

#[cfg(windows)]
pub(crate) fn remove_path_entries(install_dir: &Path) -> Vec<PathBuf> {
    use winreg::RegKey;
    use winreg::enums::{HKEY_CURRENT_USER, KEY_READ, KEY_WRITE};
    use winreg::types::ToRegValue;

    let Some(dir_str) = install_dir.to_str() else {
        return Vec::new();
    };
    let target = dir_str.trim_end_matches('\\');
    let Ok(environment) = RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey_with_flags("Environment", KEY_READ | KEY_WRITE)
    else {
        return Vec::new();
    };
    let (Ok(current_path), Ok(saved)) = (
        environment.get_value::<String, _>("Path"),
        environment.get_raw_value("Path"),
    ) else {
        return Vec::new();
    };
    let retained = current_path
        .split(';')
        .filter(|entry| !entry.trim_end_matches('\\').eq_ignore_ascii_case(target))
        .collect::<Vec<_>>()
        .join(";");
    let mut changed = retained.to_reg_value();
    changed.vtype = saved.vtype;
    if retained != current_path && environment.set_raw_value("Path", &changed).is_ok() {
        return vec![install_dir.to_path_buf()];
    }
    Vec::new()
}
