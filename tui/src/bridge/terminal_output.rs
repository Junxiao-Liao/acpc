use std::io::{self, Write};

pub(super) fn print_output_line(line: &str) -> io::Result<()> {
    writeln!(io::stdout(), "{line}")
}

pub(super) fn print_output_prompt(prompt: &str) -> io::Result<()> {
    let mut stdout = io::stdout();
    write!(stdout, "{prompt}")?;
    stdout.flush()
}

pub(super) fn print_status_line(line: &str) {
    let _ = writeln!(io::stderr(), "{line}");
}
