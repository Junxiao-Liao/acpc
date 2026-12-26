use std::io::{self, Write};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use base64::Engine as _;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::transcript_folds::line_count_label;

const MAX_OSC52_RAW_BYTES: usize = 100_000;

const HAND_OVER_LIMIT: Duration = Duration::from_millis(500);

enum ClipboardRequest {
    Copy(String),
    HandOver { done: Sender<()> },
}

static OS_CLIPBOARD: OnceLock<Option<Sender<ClipboardRequest>>> = OnceLock::new();

pub(crate) fn copy_with_notice(state: &mut TuiState, what: Option<&str>, text: &str) {
    let _ = copy_text(text);
    let characters = match text.chars().count() {
        1 => t!(app::ONE_CHARACTER),
        count => t!(app::CHARACTERS, count = count),
    };
    let amount = match text.lines().count() {
        0 | 1 => characters,
        count => t!(
            app::LINES_AND_CHARACTERS,
            lines = line_count_label(count),
            characters = characters
        ),
    };
    let notice = match what {
        Some(what) => t!(app::COPIED_WHAT, what = t!(what), amount = amount),
        None => t!(app::COPIED, amount = amount),
    };
    state.set_toast(notice, ToastKind::Success);
}

fn copy_text(text: &str) -> io::Result<()> {
    let osc_result = if text.len() <= MAX_OSC52_RAW_BYTES {
        write_osc52(text)
    } else {
        Ok(())
    };
    if let Some(os_clipboard) = OS_CLIPBOARD.get_or_init(start_os_clipboard) {
        let _ = os_clipboard.send(ClipboardRequest::Copy(text.to_owned()));
    }
    osc_result
}

pub(crate) fn hand_over_os_clipboard() {
    if let Some(Some(os_clipboard)) = OS_CLIPBOARD.get() {
        let (done, handed_over) = channel();
        let _ = os_clipboard.send(ClipboardRequest::HandOver { done });
        let _ = handed_over.recv_timeout(HAND_OVER_LIMIT);
    }
}

fn write_osc52(text: &str) -> io::Result<()> {
    let encoded = base64::engine::general_purpose::STANDARD.encode(text.as_bytes());
    let mut stdout = io::stdout();
    if std::env::var_os("TMUX").is_some() {
        write!(stdout, "\x1bPtmux;\x1b\x1b]52;c;{encoded}\x07\x1b\\")?;
    } else if std::env::var("TERM").is_ok_and(|term| term.starts_with("screen")) {
        write!(stdout, "\x1bP\x1b]52;c;{encoded}\x07\x1b\\")?;
    } else {
        write!(stdout, "\x1b]52;c;{encoded}\x07")?;
    }
    stdout.flush()
}

fn start_os_clipboard() -> Option<Sender<ClipboardRequest>> {
    let (sender, requests) = channel();
    std::thread::Builder::new()
        .name("acpc-clipboard".to_owned())
        .spawn(move || serve_os_clipboard(&requests))
        .ok()
        .map(|_| sender)
}

fn serve_os_clipboard(requests: &Receiver<ClipboardRequest>) {
    let mut clipboard: Option<arboard::Clipboard> = None;
    for request in requests {
        match request {
            ClipboardRequest::Copy(text) => {
                clipboard = clipboard
                    .or_else(|| arboard::Clipboard::new().ok())
                    .and_then(|mut opened| opened.set_text(text).is_ok().then_some(opened));
            }
            ClipboardRequest::HandOver { done } => {
                drop(clipboard.take());
                let _ = done.send(());
            }
        }
    }
}
