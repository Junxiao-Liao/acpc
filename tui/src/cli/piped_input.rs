use std::io::{BufRead, IsTerminal, Read};
use std::time::Duration;

use rust_i18n::t;
use tokio::sync::oneshot;

use crate::cli::terminal_output::write_stderr_line;
use crate::strings::cli;

const LONGEST_WAIT_FOR_A_START: Duration = Duration::from_secs(3);

pub(crate) async fn with_piped_input(prompt: String) -> anyhow::Result<String> {
    if std::io::stdin().is_terminal() {
        return Ok(prompt);
    }
    let (started_sender, started) = oneshot::channel();
    let (text_sender, text) = oneshot::channel();
    std::thread::Builder::new()
        .name("acpc-piped-input".into())
        .spawn(move || {
            let mut input = std::io::stdin().lock();
            let _ = started_sender.send(input.fill_buf().is_ok());
            let mut bytes = Vec::new();
            let _ = text_sender.send(input.read_to_end(&mut bytes).map(|_| bytes));
        })?;
    if tokio::time::timeout(LONGEST_WAIT_FOR_A_START, started)
        .await
        .is_err()
    {
        write_stderr_line(t!(cli::NO_PIPED_INPUT));
        return Ok(prompt);
    }
    let bytes = text.await??;
    let text = String::from_utf8_lossy(&bytes);
    Ok(if text.trim().is_empty() {
        prompt
    } else {
        format!("{prompt}\n\n<stdin>\n{}\n</stdin>", text.trim_end())
    })
}
