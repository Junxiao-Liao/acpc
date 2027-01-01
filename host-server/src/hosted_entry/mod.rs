#[cfg(not(all(feature = "hosted", target_os = "linux")))]
mod elsewhere;
#[cfg(all(feature = "hosted", target_os = "linux"))]
mod on_linux;

use std::path::PathBuf;

use acpc_core::diagnostics::{
    LogFields, LogLevel, check_log_file, initialize_from_environment, log, log_error,
};
use anyhow::Context;
use rust_i18n::t;

#[cfg(not(all(feature = "hosted", target_os = "linux")))]
use elsewhere as here;
#[cfg(all(feature = "hosted", target_os = "linux"))]
use on_linux as here;

pub(crate) use here::{
    check_agents_config, check_health, print_password_hash, run_agent_relay, run_server_command,
};

pub(crate) fn start_log(log_file: Option<PathBuf>, trace_acp: bool) -> anyhow::Result<()> {
    if let Some(path) = &log_file {
        check_log_file(path).with_context(|| {
            t!(
                crate::cli_strings::LOG_FILE_UNWRITABLE,
                path = path.display()
            )
            .into_owned()
        })?;
    }
    initialize_from_environment(crate::PROGRAM, None, log_file, trace_acp);
    Ok(())
}

#[cfg_attr(
    not(all(feature = "hosted", target_os = "linux")),
    expect(dead_code, reason = "elsewhere the command is only refused")
)]
pub(crate) struct Hosting {
    pub auth_config: PathBuf,
    pub agents_config: Option<PathBuf>,
    pub web_app: Option<PathBuf>,
    pub port: u16,
    pub server_folder: Option<PathBuf>,
}

#[cfg_attr(
    not(all(feature = "hosted", target_os = "linux")),
    expect(dead_code, reason = "elsewhere the command is only refused")
)]
pub(crate) enum ServerCommand {
    SetUp { port: Option<u16> },
    Serve,
    Update,
    Restore(PathBuf),
}

pub(crate) async fn run_hosted(hosting: Hosting) -> anyhow::Result<()> {
    let result = here::serve_hosted(hosting).await;
    match &result {
        Ok(()) => log(LogLevel::Info, "server", "stopped", "", &LogFields::new()),
        Err(error) => log_error("server", "stopped", format!("{error:#}"), &LogFields::new()),
    }
    result
}
