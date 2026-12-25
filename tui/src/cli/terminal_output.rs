use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};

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
    if text.is_empty() {
        return Ok(());
    }
    ANSWER_ENDS_MID_LINE.store(!text.ends_with('\n'), Ordering::Relaxed);
    write_stdout_text(text)
}

pub(crate) fn note_typed_line() {
    ANSWER_ENDS_MID_LINE.store(false, Ordering::Relaxed);
}

pub(crate) fn write_stderr_line(line: impl Display) {
    let mut stderr = io::stderr().lock();
    let continues_answer = ANSWER_ENDS_MID_LINE.swap(false, Ordering::Relaxed)
        && stderr.is_terminal()
        && io::stdout().is_terminal();
    let line_end = if continues_answer { "\n" } else { "" };
    let _ = writeln!(stderr, "{line_end}{line}");
}

pub(crate) fn write_stderr_text(text: impl Display) {
    let mut stderr = io::stderr().lock();
    let _ = write!(stderr, "{text}");
    let _ = stderr.flush();
}
