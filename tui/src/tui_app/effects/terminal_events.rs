use std::time::Duration;

use crossterm::event::{
    Event as TermEvent, EventStream, KeyCode, KeyEventKind, KeyModifiers, MouseButton,
    MouseEventKind,
};
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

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

pub(crate) fn spawn_terminal_event_reader(tx: mpsc::Sender<TermEvent>, cancel: CancellationToken) {
    tokio::spawn(async move {
        cancel
            .run_until_cancelled(forward_events(EventStream::new(), &tx))
            .await;
    });
}

async fn forward_events(mut events: EventStream, tx: &mpsc::Sender<TermEvent>) {
    while let Some(event) = events.next().await {
        let arrived = match event {
            Ok(event) if cfg!(windows) => join_pasted_keys(event, &mut events).await,
            Ok(event) => vec![event],
            Err(_) => {
                tokio::task::yield_now().await;
                continue;
            }
        };
        for event in arrived {
            if tx.send(event).await.is_err() {
                return;
            }
        }
    }
}

async fn join_pasted_keys(first: TermEvent, events: &mut EventStream) -> Vec<TermEvent> {
    let mut typed = Vec::new();
    let mut text = String::new();
    let mut next = Some(first);
    while let Some(event) = next {
        if !is_released_key(&event) {
            let Some(character) = typed_character(&event) else {
                return paste_or_keys(typed, text)
                    .into_iter()
                    .chain([event])
                    .collect();
            };
            typed.push(event);
            text.push(character);
        }
        let pause = if typed.len() < KEYS_NOBODY_TYPES_TOGETHER {
            PAUSE_THAT_ENDS_A_KEY
        } else {
            PAUSE_THAT_ENDS_A_PASTE
        };
        next = tokio::time::timeout(pause, events.next())
            .await
            .ok()
            .flatten()
            .and_then(Result::ok);
    }
    paste_or_keys(typed, text)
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
