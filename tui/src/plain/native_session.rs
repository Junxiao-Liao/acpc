use acpc_core::NativeSessionList;
use rust_i18n::t;

use crate::cli::terminal_output::{write_stderr_line, write_stdout_line};
use crate::strings::cli;

pub(crate) fn write_native_list(listed: &NativeSessionList) -> anyhow::Result<()> {
    for session in &listed.sessions {
        write_stdout_line(serde_json::to_string(session)?)?;
    }
    if listed.entries_left_out > 0 {
        write_stderr_line(t!(cli::NATIVE_LEFT_OUT, count = listed.entries_left_out));
    }
    if let Some(reason) = &listed.ended_early {
        write_stderr_line(t!(cli::NATIVE_ENDED_EARLY, reason = reason));
    }
    Ok(())
}
