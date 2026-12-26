use acpc_core::LocalEventStore;
use rust_i18n::t;
use uuid::Uuid;

use crate::cli::terminal_output::write_stdout_line;
use crate::strings::cli::UNKNOWN_LOGICAL_SESSION;

pub(crate) async fn run(
    store: &LocalEventStore,
    logical_session_id: Uuid,
    mut after_seq: i64,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        store.exists(logical_session_id).await?,
        t!(UNKNOWN_LOGICAL_SESSION, id = logical_session_id).to_string()
    );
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
