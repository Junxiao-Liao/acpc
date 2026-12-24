use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, anyhow, bail};
use rust_i18n::t;

use crate::cli_progress::{CliStatusBar, format_bytes};
use crate::self_uninstall_path::{print_removed_path_entries, remove_path_entries};
use crate::strings::cli;

pub fn run(data_dir: &Path, purge: bool, yes: bool) -> anyhow::Result<()> {
    let current_exe = env::current_exe().context(t!(cli::EXE_PATH_UNRESOLVED).to_string())?;
    let target_exe = fs::canonicalize(&current_exe).unwrap_or(current_exe);
    let install_dir = target_exe
        .parent()
        .ok_or_else(|| anyhow!(t!(cli::EXE_NO_PARENT_DIRECTORY).to_string()))?
        .to_path_buf();
    if !yes && !confirm_uninstall(&target_exe, data_dir, &install_dir, purge)? {
        return Ok(());
    }
    let remove_data = purge && data_dir.exists();
    let stage_total = 2
        + (if remove_data { 1 } else { 0 })
        + (if purge { 1 } else { 0 });
    let mut stage_index = 1;
    remove_binary_stage(&target_exe, stage_index, stage_total)?;
    stage_index += 1;
    if remove_data {
        remove_data_stage(data_dir, stage_index, stage_total)?;
        stage_index += 1;
    }
    if purge {
        remove_path_stage(&install_dir, stage_index, stage_total);
    } else if data_dir.exists() {
        println!(
            "{}",
            t!(cli::UNINSTALL_DATA_KEPT, path = data_dir.display())
        );
    }
    let complete_bar = CliStatusBar::start(
        stage_total,
        stage_total,
        t!(cli::UNINSTALL_STAGE_COMPLETE).to_string(),
    );
    complete_bar.finish_ok(t!(cli::UNINSTALL_STAGE_COMPLETE_DONE).to_string());
    println!("{}", t!(cli::UNINSTALL_DONE));
    Ok(())
}

fn confirm_uninstall(
    target_exe: &Path,
    data_dir: &Path,
    install_dir: &Path,
    purge: bool,
) -> anyhow::Result<bool> {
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
    if matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
        Ok(true)
    } else {
        println!("{}", t!(cli::UNINSTALL_CANCELLED));
        Ok(false)
    }
}

fn remove_binary_stage(
    target_exe: &Path,
    stage_index: usize,
    stage_total: usize,
) -> anyhow::Result<()> {
    let binary_bar = CliStatusBar::start(
        stage_index,
        stage_total,
        t!(cli::UNINSTALL_STAGE_BINARY).to_string(),
    );
    let removal = self_replace::self_delete().with_context(|| {
        t!(cli::UNINSTALL_CANNOT_REMOVE, path = target_exe.display()).into_owned()
    });
    match removal {
        Ok(()) => {
            binary_bar.finish_ok(t!(cli::UNINSTALL_STAGE_BINARY_DONE).to_string());
            println!(
                "{}",
                t!(cli::UNINSTALL_BINARY_REMOVED, path = target_exe.display())
            );
            Ok(())
        }
        Err(error) => {
            binary_bar.finish_err();
            Err(error)
        }
    }
}

fn remove_data_stage(
    data_dir: &Path,
    stage_index: usize,
    stage_total: usize,
) -> anyhow::Result<()> {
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
            println!(
                "{}",
                t!(cli::UNINSTALL_DATA_REMOVED, path = data_dir.display())
            );
            Ok(())
        }
        Err(error) => {
            data_bar.finish_err();
            Err(error)
        }
    }
}

fn remove_path_stage(install_dir: &Path, stage_index: usize, stage_total: usize) {
    let path_bar = CliStatusBar::start(
        stage_index,
        stage_total,
        t!(cli::UNINSTALL_STAGE_PATH).to_string(),
    );
    let removed_paths = remove_path_entries(install_dir);
    path_bar.finish_ok(t!(cli::UNINSTALL_STAGE_PATH_DONE).to_string());
    print_removed_path_entries(&removed_paths, install_dir);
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

