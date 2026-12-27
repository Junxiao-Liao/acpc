mod shell_command;
mod stdio_relay;
mod strings;

pub(crate) const STDIO_RELAY_ARGUMENT: &str = "_mcp";
pub(crate) const SHELL_COMMAND_ARGUMENT: &str = "_worker";

pub async fn run_if_requested(arguments: &[String]) -> Option<anyhow::Result<()>> {
    let (role, arguments) = arguments.split_first()?;
    match role.as_str() {
        STDIO_RELAY_ARGUMENT => {
            initialize_diagnostics();
            Some(stdio_relay::relay_stdio().await)
        }
        SHELL_COMMAND_ARGUMENT => {
            initialize_diagnostics();
            Some(shell_command::run_shell_command(arguments).await)
        }
        _ => None,
    }
}

pub(crate) fn is_worker_operation(arguments: &[String]) -> bool {
    shell_command::is_valid(arguments)
}

fn initialize_diagnostics() {
    if let Ok(token) = std::env::var("ACPC_SUBAGENT_TOKEN") {
        crate::diagnostics::register_secret(token);
    }
    if let Some(data_dir) = std::env::var("ACPC_DATA_DIR")
        .ok()
        .map(std::path::PathBuf::from)
    {
        crate::diagnostics::initialize_from_environment(Some(data_dir), None, false);
    }
}
