use std::env;
use std::fs;
use std::io::{self, IsTerminal, Write};
use std::path::Path;

use anyhow::{Context, anyhow, bail};

pub fn run(data_dir: &Path, purge: bool, yes: bool) -> anyhow::Result<()> {
    let current_exe = env::current_exe().context("could not resolve current executable path")?;
    let target_exe = fs::canonicalize(&current_exe).unwrap_or(current_exe);
    let install_dir = target_exe
        .parent()
        .ok_or_else(|| anyhow!("current executable has no parent directory"))?
        .to_path_buf();

    if !yes {
        if !io::stdin().is_terminal() {
            bail!("refusing to uninstall non-interactively without --yes");
        }
        println!("This will remove:");
        println!("  binary: {}", target_exe.display());
        if purge {
            println!("  data:   {}", data_dir.display());
            println!("  PATH:   install entry for {}", install_dir.display());
        }
        print!("Continue? [y/N]: ");
        io::stdout().flush()?;
        let mut answer = String::new();
        io::stdin().read_line(&mut answer)?;
        if !matches!(answer.trim().to_ascii_lowercase().as_str(), "y" | "yes") {
            println!("Uninstall cancelled.");
            return Ok(());
        }
    }

    remove_executable(&target_exe)?;
    println!("Removed binary: {}", target_exe.display());

    if purge {
        if data_dir.exists() {
            fs::remove_dir_all(data_dir).with_context(|| {
                format!(
                    "could not remove local data directory {}",
                    data_dir.display()
                )
            })?;
            println!("Removed local data: {}", data_dir.display());
        }
        remove_path_entries(&install_dir);
    } else if data_dir.exists() {
        println!(
            "Kept local data at {} (re-run with --purge or delete it manually to remove).",
            data_dir.display()
        );
    }

    println!("acpc has been uninstalled.");
    Ok(())
}

fn remove_executable(target_exe: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        fs::remove_file(target_exe).with_context(|| {
            format!(
                "cannot remove {} (check permissions or re-run with sudo)",
                target_exe.display()
            )
        })?;
        Ok(())
    }
    #[cfg(windows)]
    {
        let pending = target_exe.with_extension("exe.uninstall");
        let _ = fs::remove_file(&pending);
        fs::rename(target_exe, &pending)
            .with_context(|| format!("cannot remove {}", target_exe.display()))?;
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
    let exact_line = format!("export PATH=\"{dir_str}:$PATH\"");
    for name in [".zshrc", ".bashrc", ".profile"] {
        let profile = home.join(name);
        let Ok(content) = fs::read_to_string(&profile) else {
            continue;
        };
        if !content.lines().any(|line| line.trim() == exact_line) {
            continue;
        }
        let filtered: Vec<&str> = content
            .lines()
            .filter(|line| line.trim() != exact_line)
            .collect();
        let mut updated = filtered.join("\n");
        if content.ends_with('\n') && !updated.is_empty() {
            updated.push('\n');
        }
        if fs::write(&profile, updated).is_ok() {
            println!("Removed PATH entry from {}", profile.display());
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
        println!("Removed {} from user PATH", install_dir.display());
    }
}
