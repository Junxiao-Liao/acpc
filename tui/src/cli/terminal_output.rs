use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use acpc_protocol::hidden_characters::remove_hidden_characters;

static ANSWER_ENDS_MID_LINE: AtomicBool = AtomicBool::new(false);

pub(crate) fn write_stdout_line(line: impl Display) -> io::Result<()> {
    writeln!(io::stdout().lock(), "{line}")
}

pub(crate) fn write_stdout_text(text: impl Display) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    write!(stdout, "{text}")?;
    stdout.flush()
}

pub(crate) fn write_answer_text(text: &str) -> io::Result<()> {
    let text = remove_hidden_characters(text);
    if text.is_empty() {
        return Ok(());
    }
    ANSWER_ENDS_MID_LINE.store(!text.ends_with('\n'), Ordering::Relaxed);
    write_stdout_text(text)
}

pub(crate) fn end_answer_line() -> io::Result<()> {
    if ANSWER_ENDS_MID_LINE.swap(false, Ordering::Relaxed) {
        write_stdout_text("\n")?;
    }
    Ok(())
}

pub(crate) fn end_answer_line_on_terminal() -> io::Result<()> {
    if io::stdout().is_terminal() {
        end_answer_line()?;
    }
    Ok(())
}

pub(crate) fn note_typed_line() {
    if io::stdin().is_terminal() && io::stdout().is_terminal() {
        ANSWER_ENDS_MID_LINE.store(false, Ordering::Relaxed);
    }
}

pub(crate) fn write_stderr_line(line: impl Display) {
    let mut stderr = io::stderr().lock();
    let continues_answer = stderr.is_terminal()
        && io::stdout().is_terminal()
        && ANSWER_ENDS_MID_LINE.swap(false, Ordering::Relaxed);
    let line_end = if continues_answer { "\n" } else { "" };
    let line = line.to_string();
    let line = remove_hidden_characters(&line);
    let _ = writeln!(stderr, "{line_end}{line}");
}
