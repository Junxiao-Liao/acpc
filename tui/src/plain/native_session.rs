use acpc_protocol::native_sessions::NativeSession;

use crate::cli::terminal_output::write_stdout_line;

pub(crate) fn write_native_list(sessions: &[NativeSession]) -> anyhow::Result<()> {
    for session in sessions {
        write_stdout_line(serde_json::to_string(session)?)?;
    }
    Ok(())
}
