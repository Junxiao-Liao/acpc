use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail};
use rust_i18n::t;

use crate::cli_progress::{CliStatusBar, format_bytes};
use crate::strings::cli;

pub fn run(data_dir: &Path, purge: bool, yes: bool) -> anyhow::Result<()> {
    let current_exe = env::current_exe().context(t!(cli::EXE_PATH_UNRESOLVED).to_string())?;
    let target_exe = fs::canonicalize(&current_exe).unwrap_or(current_exe);
    let install_dir = target_exe
        .parent()
        .ok_or_else(|| anyhow!(t!(cli::EXE_NO_PARENT_DIRECTORY).to_string()))?
        .to_path_buf();

    if !yes {
        if !io::stdin().is_terminal() {
            bail!(t!(cli::UNINSTALL_REQUIRES_YES).to_string());
        }
        println!("{}", t!(cli::UNINSTALL_REMOVE_HEADER));
        println!(
            "{}",
            t!(
                cli::UNINSTALL_REMOVE_BINARY_LINE,
                path = target_exe.display()
            )
        );
        if purge {
            println!(
                "{}",
                t!(cli::UNINSTALL_REMOVE_DATA_LINE, path = data_dir.display())
            );
            println!(
                "{}",
                t!(
                    cli::UNINSTALL_REMOVE_PATH_LINE,
                    path = install_dir.display()
                )
            );
        }
        print!("{}", t!(cli::UNINSTALL_CONFIRM_PROMPT));
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            println!("{}", t!(cli::UNINSTALL_CANCELLED));
            return Ok(());
        }
    }

    let remove_data = purge && data_dir.exists();
    let stage_total = 2
        + (if remove_data { 1 } else { 0 })
        + (if purge { 1 } else { 0 });
    let mut stage_index = 1;

    let binary_bar = CliStatusBar::start(
        stage_index,
        stage_total,
        t!(cli::UNINSTALL_STAGE_BINARY).to_string(),
    );
    match remove_executable(&target_exe) {
        Ok(()) => {
            binary_bar.finish_ok(t!(cli::UNINSTALL_STAGE_BINARY_DONE).to_string());
        }
        Err(error) => {
            binary_bar.finish_err();
            return Err(error);
        }
    }
    println!(
        "{}",
        t!(cli::UNINSTALL_BINARY_REMOVED, path = target_exe.display())
    );
    stage_index += 1;

    if remove_data {
        let mut data_bar = CliStatusBar::start(
            stage_index,
            stage_total,
            t!(cli::UNINSTALL_STAGE_DATA).to_string(),
        );
        let removal_result = remove_data_dir_with_progress(data_dir, &mut data_bar)
            .with_context(|| {
                t!(cli::UNINSTALL_DATA_REMOVE_FAILED, path = data_dir.display()).into_owned()
            });
        match removal_result {
            Ok(()) => {
                data_bar.finish_ok(t!(cli::UNINSTALL_STAGE_DATA_DONE).to_string());
            }
            Err(error) => {
                data_bar.finish_err();
                return Err(error);
            }
        }
        println!(
            "{}",
            t!(cli::UNINSTALL_DATA_REMOVED, path = data_dir.display())
        );
        stage_index += 1;
    }

    if purge {
        let path_bar = CliStatusBar::start(
            stage_index,
            stage_total,
            t!(cli::UNINSTALL_STAGE_PATH).to_string(),
        );
        let removed_paths = remove_path_entries(&install_dir);
        path_bar.finish_ok(t!(cli::UNINSTALL_STAGE_PATH_DONE).to_string());
        #[cfg(unix)]
        {
            for profile in removed_paths {
                println!(
                    "{}",
                    t!(cli::UNINSTALL_PATH_ENTRY_REMOVED, path = profile.display())
                );
            }
        }
        #[cfg(windows)]
        {
            if !removed_paths.is_empty() {
                println!(
                    "{}",
                    t!(
                        cli::UNINSTALL_USER_PATH_REMOVED,
                        path = install_dir.display()
                    )
                );
            }
        }
        stage_index += 1;
    } else if data_dir.exists() {
        println!(
            "{}",
            t!(cli::UNINSTALL_DATA_KEPT, path = data_dir.display())
        );
    }

    let complete_bar = CliStatusBar::start(
        stage_index,
        stage_total,
        t!(cli::UNINSTALL_STAGE_COMPLETE).to_string(),
    );
    complete_bar.finish_ok(t!(cli::UNINSTALL_STAGE_COMPLETE_DONE).to_string());
    println!("{}", t!(cli::UNINSTALL_DONE));
    Ok(())
}

fn remove_executable(target_exe: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        fs::remove_file(target_exe).with_context(|| {
            t!(cli::UNINSTALL_CANNOT_REMOVE, path = target_exe.display()).into_owned()
        })?;
        Ok(())
    }
    #[cfg(windows)]
    {
        let pending = target_exe.with_extension("exe.uninstall");
        let _ = fs::remove_file(&pending);
        fs::rename(target_exe, &pending).with_context(|| {
            t!(
                cli::UNINSTALL_CANNOT_REMOVE_PLAIN,
                path = target_exe.display()
            )
            .into_owned()
        })?;
        let escaped = pending.display().to_string().replace('"', "\"\"");
        let _ = std::process::Command::new("cmd")
            .args([
                "/C",
                &format!("ping 127.0.0.1 -n 2 >NUL & del /F /Q \"{escaped}\""),
            ])
            .spawn();
        Ok(())
    }
}

struct RemovalPlan {
    entries: Vec<RemovalEntry>,
    total_bytes: u64,
}

struct RemovalEntry {
    path: PathBuf,
    is_directory: bool,
    byte_size: u64,
    depth: usize,
}

fn remove_data_dir_with_progress(data_dir: &Path, bar: &mut CliStatusBar) -> anyhow::Result<()> {
    let plan = scan_removal_plan(data_dir)?;
    let total_items = plan.entries.len() as u64 + 1;
    let total_bytes = plan.total_bytes;
    let mut completed = 0_u64;
    let mut bytes_done = 0_u64;
    update_data_progress(bar, completed, total_items, bytes_done, total_bytes);
    for entry in plan.entries {
        if entry.is_directory {
            fs::remove_dir(&entry.path)?;
        } else {
            fs::remove_file(&entry.path)?;
        }
        completed += 1;
        bytes_done = bytes_done.saturating_add(entry.byte_size);
        update_data_progress(bar, completed, total_items, bytes_done, total_bytes);
    }
    fs::remove_dir(data_dir)?;
    completed += 1;
    update_data_progress(bar, completed, total_items, bytes_done, total_bytes);
    Ok(())
}

fn scan_removal_plan(root: &Path) -> anyhow::Result<RemovalPlan> {
    let mut entries = Vec::new();
    let mut directories = vec![root.to_path_buf()];
    let mut total_bytes = 0_u64;
    while let Some(directory) = directories.pop() {
        for entry in fs::read_dir(&directory)? {
            let entry = entry?;
            let path = entry.path();
            let metadata = fs::symlink_metadata(&path)?;
            let is_directory = metadata.file_type().is_dir();
            let byte_size = if is_directory { 0 } else { metadata.len() };
            let depth = path
                .strip_prefix(root)
                .map(|relative| relative.components().count())
                .unwrap_or(1);
            if is_directory {
                directories.push(path.clone());
            }
            total_bytes = total_bytes.saturating_add(byte_size);
            entries.push(RemovalEntry {
                path,
                is_directory,
                byte_size,
                depth,
            });
        }
    }
    entries.sort_by(|left, right| right.depth.cmp(&left.depth));
    Ok(RemovalPlan {
        entries,
        total_bytes,
    })
}

fn update_data_progress(
    bar: &mut CliStatusBar,
    completed: u64,
    total_items: u64,
    bytes_done: u64,
    total_bytes: u64,
) {
    let detail = t!(
        cli::UNINSTALL_DATA_PROGRESS,
        completed = completed,
        total = total_items,
        bytes_done = format_bytes(bytes_done),
        bytes_total = format_bytes(total_bytes)
    )
    .to_string();
    bar.set_items(completed, total_items, &detail);
}

#[cfg(unix)]
fn remove_path_entries(install_dir: &Path) -> Vec<PathBuf> {
    let mut removed_profiles = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return removed_profiles;
    };
    let Some(dir_str) = install_dir.to_str() else {
        return removed_profiles;
    };
    let canonical_install =
        fs::canonicalize(install_dir).unwrap_or_else(|_| install_dir.to_path_buf());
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
        fs::canonicalize(dir)
            .map(|resolved| resolved == canonical_install)
            .unwrap_or(false)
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
fn remove_path_entries(install_dir: &Path) -> Vec<PathBuf> {
    let Some(dir_str) = install_dir.to_str() else {
        return Vec::new();
    };
    let escaped = dir_str.replace('\'', "''");
    let script = format!(
        "$p = [Environment]::GetEnvironmentVariable('Path', 'User'); \
         if ($p) {{ \
           $target = '{escaped}'.TrimEnd('\\'); \
           $parts = $p.Split(';') | Where-Object {{ $_ -and ($_.TrimEnd('\\') -ine $target) }}; \
           [Environment]::SetEnvironmentVariable('Path', ($parts -join ';'), 'User') \
         }}"
    );
    if let Ok(status) = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .status()
        && status.success()
    {
        return vec![install_dir.to_path_buf()];
    }
    Vec::new()
}
