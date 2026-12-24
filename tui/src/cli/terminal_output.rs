use std::fmt::Display;
use std::io::{self, Write};

pub(crate) fn write_stdout_line(line: impl Display) -> io::Result<()> {
    writeln!(io::stdout().lock(), "{line}")
}

pub(crate) fn write_stdout_text(text: impl Display) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    write!(stdout, "{text}")?;
    stdout.flush()
}

pub(crate) fn write_stderr_line(line: impl Display) {
    let _ = writeln!(io::stderr().lock(), "{line}");
}

pub(crate) fn write_stderr_text(text: impl Display) {
    let mut stderr = io::stderr().lock();
    let _ = write!(stderr, "{text}");
    let _ = stderr.flush();
}
