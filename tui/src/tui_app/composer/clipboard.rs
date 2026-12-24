use std::io::{self, Write};

use base64::Engine as _;

const MAX_OSC52_RAW_BYTES: usize = 100_000;

pub fn copy_text(text: &str) -> io::Result<()> {
    let osc_result = if text.len() <= MAX_OSC52_RAW_BYTES {
        write_osc52(text)
    } else {
        Ok(())
    };
    let owned = text.to_owned();
    let _ = std::thread::Builder::new()
        .name("acpc-clipboard".to_owned())
        .spawn(move || {
            let _ = try_os_clipboard(&owned);
        });
    osc_result
}

fn write_osc52(text: &str) -> io::Result<()> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let mut stdout = io::stdout();
    if std::env::var_os("TMUX").is_some() {
        write!(stdout, "\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\")?;
    } else if std::env::var("TERM")
        .map(|term| term.starts_with("screen"))
        .unwrap_or(false)
    {
        write!(stdout, "\x1bP\x1b]52;c;{encoded}\x07\x1b\\")?;
    } else {
        write!(stdout, "\x1b]52;c;{encoded}\x07")?;
    }
    stdout.flush()
}

fn try_os_clipboard(text: &str) -> bool {
    arboard::Clipboard::new()
        .and_then(|mut clipboard| clipboard.set_text(text.to_owned()))
        .is_ok()
}
