use std::io;
use std::thread::{Builder, JoinHandle};
use std::time::Duration;

use crossterm::event::{
    Event as TermEvent, EventStream, KeyCode, KeyEventKind, KeyModifiers, MouseButton,
    MouseEventKind, poll, read,
};
use tokio::sync::mpsc;

const READER_THREAD: &str = "terminal-input";
pub(crate) const WAITING_EVENTS: usize = 256;
const LONGEST_WAIT_FOR_A_KEY: Duration = Duration::from_secs(60 * 60);
const PAUSE_AFTER_A_FAILED_READ: Duration = Duration::from_millis(50);
const PAUSE_THAT_ENDS_A_KEY: Duration = Duration::from_millis(8);
const PAUSE_THAT_ENDS_A_PASTE: Duration = Duration::from_millis(30);
const KEYS_NOBODY_TYPES_TOGETHER: usize = 3;
const KEYS_THAT_CAN_ACT: [char; 2] = ['\n', '\t'];

pub(crate) fn push_coalesced(batch: &mut Vec<TermEvent>, ev: TermEvent) {
    match (batch.last_mut(), &ev) {
        (Some(TermEvent::Resize(width, height)), TermEvent::Resize(next_width, next_height)) => {
            *width = *next_width;
            *height = *next_height;
            return;
        }
        (Some(TermEvent::Mouse(previous)), TermEvent::Mouse(next))
            if matches!(
                (previous.kind, next.kind),
                (MouseEventKind::Moved, MouseEventKind::Moved)
                    | (
                        MouseEventKind::Drag(MouseButton::Left),
                        MouseEventKind::Drag(MouseButton::Left)
                    )
            ) =>
        {
            *previous = *next;
            return;
        }
        _ => {}
    }
    batch.push(ev);
}

pub(crate) async fn next_terminal_event(events: &mut mpsc::Receiver<TermEvent>) -> TermEvent {
    match events.recv().await {
        Some(event) => event,
        None => std::future::pending::<TermEvent>().await,
    }
}

pub(crate) struct TerminalEventReader {
    wakes_the_reader_when_dropped: EventStream,
    thread: JoinHandle<()>,
}

pub(crate) fn start_terminal_event_reader()
-> io::Result<(TerminalEventReader, mpsc::Receiver<TermEvent>)> {
    let (arrived, events) = mpsc::channel(WAITING_EVENTS);
    let wakes_the_reader_when_dropped = EventStream::new();
    let thread = Builder::new()
        .name(READER_THREAD.to_owned())
        .spawn(move || forward_events(&arrived))?;
    let reader = TerminalEventReader {
        wakes_the_reader_when_dropped,
        thread,
    };
    Ok((reader, events))
}

impl TerminalEventReader {
    pub(crate) fn stop(self, events: mpsc::Receiver<TermEvent>) {
        drop(events);
        drop(self.wakes_the_reader_when_dropped);
        let _ = self.thread.join();
    }
}

fn forward_events(arrived: &mpsc::Sender<TermEvent>) {
    while !arrived.is_closed() {
        let Ok(events) = next_events() else {
            std::thread::sleep(PAUSE_AFTER_A_FAILED_READ);
            continue;
        };
        for event in events {
            if arrived.blocking_send(event).is_err() {
                return;
            }
        }
    }
}

fn next_events() -> io::Result<Vec<TermEvent>> {
    match event_within(LONGEST_WAIT_FOR_A_KEY)? {
        Some(event) if cfg!(windows) => join_pasted_keys(event),
        event => Ok(event.into_iter().collect()),
    }
}

fn event_within(longest: Duration) -> io::Result<Option<TermEvent>> {
    if poll(longest)? {
        read().map(Some)
    } else {
        Ok(None)
    }
}

fn join_pasted_keys(first: TermEvent) -> io::Result<Vec<TermEvent>> {
    let mut typed = Vec::new();
    let mut text = String::new();
    let mut next = Some(first);
    while let Some(event) = next {
        if !is_released_key(&event) {
            let Some(character) = typed_character(&event) else {
                return Ok(paste_or_keys(typed, text)
                    .into_iter()
                    .chain([event])
                    .collect());
            };
            typed.push(event);
            text.push(character);
        }
        let pause = if typed.len() < KEYS_NOBODY_TYPES_TOGETHER {
            PAUSE_THAT_ENDS_A_KEY
        } else {
            PAUSE_THAT_ENDS_A_PASTE
        };
        next = event_within(pause)?;
    }
    Ok(paste_or_keys(typed, text))
}

fn is_released_key(event: &TermEvent) -> bool {
    matches!(event, TermEvent::Key(key) if key.kind == KeyEventKind::Release)
}

fn typed_character(event: &TermEvent) -> Option<char> {
    let TermEvent::Key(key) = event else {
        return None;
    };
    let alt_graph = KeyModifiers::CONTROL | KeyModifiers::ALT;
    let held = key.modifiers.difference(KeyModifiers::SHIFT);
    match key.code {
        KeyCode::Char(character) if held.is_empty() || held == alt_graph => Some(character),
        KeyCode::Enter if key.modifiers.is_empty() => Some('\n'),
        KeyCode::Tab if key.modifiers.is_empty() => Some('\t'),
        _ => None,
    }
}

fn paste_or_keys(typed: Vec<TermEvent>, text: String) -> Vec<TermEvent> {
    let several_lines_or_columns = text
        .trim_matches(KEYS_THAT_CAN_ACT)
        .contains(KEYS_THAT_CAN_ACT);
    if several_lines_or_columns {
        vec![TermEvent::Paste(text)]
    } else {
        typed
    }
}
