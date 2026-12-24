use acpc_core::LocalEventStore;
use uuid::Uuid;

use crate::cli::terminal_output::write_stdout_line;

pub(crate) async fn run(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    mut after_seq: i64,
) -> anyhow::Result<()> {
    loop {
        let events = store.replay(logical_session_id, after_seq).await?;
        if events.is_empty() {
            return Ok(());
        }
        for event in events {
            after_seq = event.seq;
            write_stdout_line(serde_json::to_string(&event)?)?;
        }
    }
}
