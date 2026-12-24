use crossterm::event::{self, Event as TermEvent};
use futures_util::StreamExt;
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;

pub(crate) fn push_coalesced(batch: &mut Vec<TermEvent>, ev: TermEvent) {
    if let Some(last) = batch.last_mut() {
        match (last, &ev) {
            (TermEvent::Resize(_, _), TermEvent::Resize(_, _)) => {
                *batch.last_mut().unwrap() = ev;
                return;
            }
            (TermEvent::Mouse(prev), TermEvent::Mouse(next))
                if matches!(
                    (prev.kind, next.kind),
                    (
                        crossterm::event::MouseEventKind::Moved,
                        crossterm::event::MouseEventKind::Moved
                    ) | (
                        crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                        crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left)
                    )
                ) =>
            {
                *prev = *next;
                return;
            }
            _ => {}
        }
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
