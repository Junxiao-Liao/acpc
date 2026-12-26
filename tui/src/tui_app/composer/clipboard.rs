use std::io::{self, Write};
use std::sync::OnceLock;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use base64::Engine as _;
use rust_i18n::t;

use crate::strings::app;
use crate::tui_app::state::{ToastKind, TuiState};
use crate::tui_app::stored_conversation::StoredConversation;
use crate::tui_app::transcript_folds::line_count_label;

const MAX_OSC52_RAW_BYTES: usize = 8 * 1024 * 1024;

const HAND_OVER_LIMIT: Duration = Duration::from_millis(500);

enum ClipboardRequest {
    Copy {
        text: String,
        accepted: Sender<bool>,
    },
    HandOver {
        done: Sender<()>,
    },
}

static OS_CLIPBOARD: OnceLock<Option<Sender<ClipboardRequest>>> = OnceLock::new();

pub(crate) fn copy_with_notice(state: &mut TuiState, what: Option<&str>, text: &str) {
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
    copy_and_say(state, text, notice.into_owned());
}

pub(crate) fn copy_conversation(state: &mut TuiState, conversation: &StoredConversation) {
    let turns = match conversation.turns {
        1 => t!(app::ONE_TURN),
        count => t!(app::TURNS, count = count),
    };
    let what = t!(app::COPIED_CONVERSATION);
    let notice = t!(app::COPIED_WHAT, what = what, amount = turns).into_owned();
    copy_and_say(state, &conversation.markdown, notice);
}

fn copy_and_say(state: &mut TuiState, text: &str, copied: String) {
    if copy_text(text) {
        state.set_toast(copied, ToastKind::Success);
    } else {
        state.set_toast(t!(app::COPY_FAILED), ToastKind::Error);
    }
}

fn copy_text(text: &str) -> bool {
    let sent_to_terminal = text.len() <= MAX_OSC52_RAW_BYTES && write_osc52(text).is_ok();
    let Some(os_clipboard) = OS_CLIPBOARD.get_or_init(start_os_clipboard) else {
        return sent_to_terminal;
    };
    let (accepted, acceptance) = channel();
    let text = text.to_owned();
    let asked = os_clipboard.send(ClipboardRequest::Copy { text, accepted });
    let is_accepted = || asked.is_ok() && acceptance.recv_timeout(HAND_OVER_LIMIT) == Ok(true);
    sent_to_terminal || is_accepted()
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
            ClipboardRequest::Copy { text, accepted } => {
                clipboard = clipboard
                    .or_else(|| arboard::Clipboard::new().ok())
                    .and_then(|mut opened| opened.set_text(text).is_ok().then_some(opened));
                let _ = accepted.send(clipboard.is_some());
            }
            ClipboardRequest::HandOver { done } => {
                drop(clipboard.take());
                let _ = done.send(());
            }
        }
    }
}
