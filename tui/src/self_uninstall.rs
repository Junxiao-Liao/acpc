use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::Path;

use anyhow::{Context, anyhow, bail};
use rust_i18n::t;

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

    remove_executable(&target_exe)?;
    println!(
        "{}",
        t!(cli::UNINSTALL_BINARY_REMOVED, path = target_exe.display())
    );

    if purge {
        if data_dir.exists() {
            fs::remove_dir_all(data_dir).with_context(|| {
                t!(cli::UNINSTALL_DATA_REMOVE_FAILED, path = data_dir.display()).into_owned()
            })?;
            println!(
                "{}",
                t!(cli::UNINSTALL_DATA_REMOVED, path = data_dir.display())
            );
        }
        remove_path_entries(&install_dir);
    } else if data_dir.exists() {
        println!(
            "{}",
            t!(cli::UNINSTALL_DATA_KEPT, path = data_dir.display())
        );
    }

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

#[cfg(unix)]
fn remove_path_entries(install_dir: &Path) {
    let Some(home) = dirs::home_dir() else {
        return;
    };
    let Some(dir_str) = install_dir.to_str() else {
        return;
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
            println!(
                "{}",
                t!(cli::UNINSTALL_PATH_ENTRY_REMOVED, path = profile.display())
            );
        }
    }
}

#[cfg(windows)]
fn remove_path_entries(install_dir: &Path) {
    let Some(dir_str) = install_dir.to_str() else {
        return;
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
        println!(
            "{}",
            t!(
                cli::UNINSTALL_USER_PATH_REMOVED,
                path = install_dir.display()
            )
        );
    }
}
