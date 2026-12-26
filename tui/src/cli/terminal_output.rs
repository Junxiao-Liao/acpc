use std::fmt::Display;
use std::io::{self, IsTerminal, Write};
use std::sync::atomic::{AtomicBool, Ordering};

use acpc_protocol::hidden_characters::remove_hidden_characters;
use unicode_width::UnicodeWidthStr;

static ANSWER_ENDS_MID_LINE: AtomicBool = AtomicBool::new(false);
static STDOUT_CLOSED: AtomicBool = AtomicBool::new(false);

pub(crate) fn stdout_is_closed() -> bool {
    STDOUT_CLOSED.load(Ordering::Relaxed)
}

fn write_stdout(text: std::fmt::Arguments<'_>) -> io::Result<()> {
    let mut stdout = io::stdout().lock();
    stdout
        .write_fmt(text)
        .and_then(|()| stdout.flush())
        .inspect_err(|error| {
            if error.kind() == io::ErrorKind::BrokenPipe {
                STDOUT_CLOSED.store(true, Ordering::Relaxed);
            }
        })
}

pub(crate) fn write_stdout_line(line: impl Display) -> io::Result<()> {
    write_stdout(format_args!("{line}\n"))
}

pub(crate) fn write_stdout_table<const COLUMNS: usize>(
    rows: &[[String; COLUMNS]],
) -> io::Result<()> {
    table_lines(rows, io::stdout().is_terminal())
        .iter()
        .try_for_each(write_stdout_line)
}

pub(crate) fn table_lines<const COLUMNS: usize>(
    rows: &[[String; COLUMNS]],
    aligned: bool,
) -> Vec<String> {
    let rows = rows
        .iter()
        .map(|row| row.each_ref().map(|cell| remove_hidden_characters(cell)))
        .collect::<Vec<_>>();
    let widths = rows.iter().fold([0; COLUMNS], |mut widths, row| {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = cell.width().max(*width);
        }
        widths
    });
    rows.iter()
        .map(|row| {
            let line = row
                .iter()
                .zip(widths)
                .map(|(cell, width)| {
                    if aligned {
                        format!("{cell}{}", " ".repeat(width - cell.width() + 2))
                    } else {
                        format!("{cell}\t")
                    }
                })
                .collect::<String>();
            line.trim_end().to_owned()
        })
        .collect()
}

pub(crate) fn write_stdout_text(text: impl Display) -> io::Result<()> {
    write_stdout(format_args!("{text}"))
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
