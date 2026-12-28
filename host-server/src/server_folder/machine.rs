use std::path::PathBuf;
use std::process::Stdio;

use anyhow::{bail, ensure};
use rust_i18n::t;
use sysinfo::System;
use tokio::process::Command;

use super::say;
use super::strings::{MACHINE_NOT_READY, NO_MEMORY_LIMITS, NO_SWAP, NOT_AS_ROOT};

const INSTALL_PODMAN: &str = "sudo apt install -y podman";
const INSTALL_SWAP: &str = "sudo apt install -y zram-tools";

pub(super) fn find_program(name: &str) -> Option<PathBuf> {
    let folders = std::env::var_os("PATH")?;
    std::env::split_paths(&folders)
        .map(|folder| folder.join(name))
        .find(|path| path.is_file())
}

async fn stays_after_sign_out(user: &str) -> bool {
    let answer = Command::new("loginctl")
        .args(["show-user", user, "--property=Linger"])
        .stdin(Stdio::null())
        .output()
        .await;
    answer.is_ok_and(|answer| answer.stdout.trim_ascii() == b"Linger=yes")
}

async fn podman_limits_memory() -> bool {
    super::services::start_message_bus().await;
    let answer = Command::new("podman")
        .args([
            "info",
            "--format",
            "{{.Host.CgroupManager}} {{.Host.CgroupControllers}}",
        ])
        .stdin(Stdio::null())
        .output()
        .await;
    answer.is_ok_and(|answer| {
        let answer = String::from_utf8_lossy(&answer.stdout).into_owned();
        answer.starts_with("systemd") && answer.contains("memory")
    })
}

fn has_swap() -> bool {
    let mut system = System::new();
    system.refresh_memory();
    system.total_swap() > 0
}

pub(super) async fn check() -> anyhow::Result<()> {
    ensure!(
        !rustix::process::getuid().is_root(),
        t!(NOT_AS_ROOT).into_owned()
    );
    let user = std::env::var("USER").unwrap_or_default();
    let mut missing = Vec::new();
    if find_program("podman").is_none() {
        missing.push(INSTALL_PODMAN.to_owned());
    }
    if !stays_after_sign_out(&user).await {
        missing.push(format!("sudo loginctl enable-linger {user}"));
    }
    if !missing.is_empty() {
        if !has_swap() {
            missing.push(INSTALL_SWAP.to_owned());
        }
        bail!(t!(MACHINE_NOT_READY, commands = missing.join("\n")).into_owned());
    }
    ensure!(
        podman_limits_memory().await,
        t!(NO_MEMORY_LIMITS).into_owned()
    );
    if !has_swap() {
        say(&t!(NO_SWAP, command = INSTALL_SWAP));
    }
    Ok(())
}
