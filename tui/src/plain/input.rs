use crate::cli::terminal_output::note_typed_line;

pub(crate) struct TerminalInput {
    lines: tokio::sync::mpsc::Receiver<std::io::Result<String>>,
}

impl TerminalInput {
    pub(crate) fn new() -> std::io::Result<Self> {
        let (sender, lines) = tokio::sync::mpsc::channel(8);
        std::thread::Builder::new()
            .name("acpc-terminal-input".into())
            .spawn(move || {
                use std::io::BufRead;
                for line in std::io::stdin().lock().lines() {
                    let failed = line.is_err();
                    note_typed_line();
                    if sender.blocking_send(line).is_err() || failed {
                        break;
                    }
                }
            })?;
        Ok(Self { lines })
    }

    pub(crate) async fn next_line(&mut self) -> std::io::Result<Option<String>> {
        self.lines.recv().await.transpose()
    }
}
