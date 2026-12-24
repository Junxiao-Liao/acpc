use crossterm::event::{self, Event as TermEvent, MouseButton, MouseEventKind};
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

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
        let mut events = event::EventStream::new();
        loop {
            tokio::select! {
                _ = cancel.cancelled() => break,
                next = events.next() => {
                    match next {
                        Some(Ok(event)) => {
                            if tx.send(event).await.is_err() {
                                break;
                            }
                        }
                        Some(Err(_)) => tokio::task::yield_now().await,
                        None => break,
                    }
                }
            }
        }
        drop(events);
    });
}
