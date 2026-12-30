use std::io::{self, Write};
use std::thread;
use std::time::Duration;

const PASTE_START: &str = "\x1b[200~";
const PASTE_END: &str = "\x1b[201~";
const PAUSE_BETWEEN_KEYS: Duration = Duration::from_millis(70);
const PAUSE_AFTER_A_PASTE: Duration = Duration::from_millis(400);
const KEYS_IN_THE_WINDOWS_FORMAT: [(&str, &str); 5] = [
    ("\x1b\r", "\x1b[13;28;13;1;2;1_\x1b[13;28;13;0;2;1_"),
    ("\x1b\x7f", "\x1b[8;14;8;1;2;1_\x1b[8;14;8;0;2;1_"),
    ("\x1b[127;5u", "\x1b[8;14;127;1;8;1_\x1b[8;14;127;0;8;1_"),
    ("\x1b[27u", "\x1b[27;1;27;1;0;1_\x1b[27;1;27;0;0;1_"),
    ("\x08", "\x1b[72;35;8;1;8;1_\x1b[72;35;8;0;8;1_"),
];

pub(crate) fn write_like_a_windows_terminal(writer: &mut impl Write, keys: &str) -> io::Result<()> {
    for part in keys.split_inclusive(PASTE_END) {
        let (typed, pasted) = part.split_once(PASTE_START).unwrap_or((part, ""));
        let typed = KEYS_IN_THE_WINDOWS_FORMAT
            .iter()
            .fold(typed.to_owned(), |typed, (key, windows)| {
                typed.replace(key, windows)
            });
        for run in typed.split_inclusive(['\r', '\t']) {
            let text = run.trim_end_matches(['\r', '\t']);
            write_at_once(writer, text)?;
            write_at_once(writer, &run[text.len()..])?;
        }
        if !pasted.is_empty() {
            let pasted = pasted.trim_end_matches(PASTE_END).replace('\n', "\r");
            write_at_once(writer, &pasted)?;
            thread::sleep(PAUSE_AFTER_A_PASTE);
        }
    }
    Ok(())
}

fn write_at_once(writer: &mut impl Write, keys: &str) -> io::Result<()> {
    if keys.is_empty() {
        return Ok(());
    }
    writer.write_all(keys.as_bytes())?;
    writer.flush()?;
    thread::sleep(PAUSE_BETWEEN_KEYS);
    Ok(())
}
