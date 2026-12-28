use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rust_i18n::t;

use super::{Hosting, ServerCommand};
use crate::cli_strings::HOSTING_NEEDS_LINUX;

fn refused<T>() -> anyhow::Result<T> {
    Err(anyhow::anyhow!(t!(HOSTING_NEEDS_LINUX).into_owned()))
}

pub(super) async fn serve_hosted(_: Hosting) -> anyhow::Result<()> {
    refused()
}

pub(crate) async fn run_server_command(_: ServerCommand, _: Option<PathBuf>) -> anyhow::Result<()> {
    refused()
}

pub(crate) async fn check_agents_config(_: &Path) -> anyhow::Result<()> {
    refused()
}

pub(crate) async fn run_agent_relay(_: &Path, _: &[String]) -> anyhow::Result<ExitCode> {
    refused()
}

pub(crate) async fn check_health(_: u16) -> anyhow::Result<()> {
    refused()
}

pub(crate) async fn send_test_mail(_: &Path, _: &str) -> anyhow::Result<()> {
    refused()
}
