mod arguments;
mod native_session;
mod replay;
mod session_output;
mod terminal;
mod terminal_approvals;
mod terminal_input;
mod terminal_session;

use std::path::PathBuf;

use anyhow::{Context, anyhow};
use arguments::Arguments;
use clap::Parser;
use terminal_session::TerminalSessionContext;
use uuid::Uuid;

use acpc_core::NativeConnection;
use acpc_core::connect;
use acpc_core::local_events::LocalEventStore;
use acpc_core::peer::Peer;
use acpc_core::registry::Harness;
use acpc_core::registry_file::RegistrySource;
use acpc_protocol::events::Event;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let Arguments {
        registry,
        harness,
        cwd,
        prompt,
        list_native,
        import_native,
        replay,
        after_seq,
        data_dir,
    } = Arguments::parse();
    if let Some(logical_session_id) = replay {
        let data_dir = resolve_data_dir(data_dir)?;
        let store = LocalEventStore::open(&data_dir).await?;
        return replay::run(&store, logical_session_id, after_seq.unwrap_or(0)).await;
    }

    let registry_path = registry.ok_or_else(|| anyhow!("registry argument is required"))?;
    let harness_id = harness.ok_or_else(|| anyhow!("harness argument is required"))?;
    let cwd = std::fs::canonicalize(&cwd)
        .with_context(|| format!("failed to resolve {}", cwd.display()))?;
    let registry_source = RegistrySource::open(&registry_path).await?;
    let registry = registry_source.snapshot().await;
    let harness = registry.harness(&harness_id)?;
    let wire_cwd = harness.wire_cwd(&cwd)?.to_owned();
    let transport = connect(harness, &cwd).await?;
    let mut connection = NativeConnection::open(Peer::new(transport)).await?;
    if list_native {
        let listed = connection.list_sessions(&wire_cwd).await;
        connection.shutdown().await;
        let sessions = listed?;
        return native_session::write_native_list(&sessions);
    }

    let (mut session, imported_updates) =
        native_session::select_session(connection, &wire_cwd, import_native.as_deref()).await?;
    let result = async {
        let data_dir = resolve_data_dir(data_dir)?;
        let store = LocalEventStore::open(&data_dir).await?;
        let logical_session_id = Uuid::new_v4();
        store.create(logical_session_id, &wire_cwd).await?;
        store
            .append(
                logical_session_id,
                Event::HarnessBound {
                    harness_id: harness_id.clone(),
                    native_session_id: session.native_id.clone(),
                },
            )
            .await?;
        for update in imported_updates {
            store
                .append(logical_session_id, Event::AgentUpdate { update })
                .await?;
        }
        eprintln!("Session: {logical_session_id}");
        let mut current_harness = harness_id.clone();
        let mut context = TerminalSessionContext {
            registry: &registry_source,
            local_cwd: &cwd,
            current_harness: &mut current_harness,
            current_is_local: matches!(harness, Harness::Stdio { .. }),
        };
        terminal::run(
            &mut session,
            &store,
            logical_session_id,
            prompt,
            &mut context,
        )
        .await
    }
    .await;
    session.shutdown().await;
    result
}

fn resolve_data_dir(data_dir: Option<PathBuf>) -> anyhow::Result<PathBuf> {
    match data_dir {
        Some(data_dir) => Ok(data_dir),
        None => default_data_dir(),
    }
}

fn default_data_dir() -> anyhow::Result<PathBuf> {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .map(|dir| dir.join("acpc"))
        .ok_or_else(|| anyhow!("no local state directory is available"))
}
