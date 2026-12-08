mod arguments;
mod replay;
mod session_output;
mod terminal;

use std::path::PathBuf;

use anyhow::{Context, anyhow};
use arguments::Arguments;
use clap::Parser;
use uuid::Uuid;

use acpc_core::connect;
use acpc_core::local_events::LocalEventStore;
use acpc_core::peer::Peer;
use acpc_core::registry::Harness;
use acpc_core::registry_file::load_registry;
use acpc_core::session::Session;
use acpc_protocol::events::Event;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let Arguments {
        registry,
        harness,
        cwd,
        prompt,
        replay,
        after_seq,
        data_dir,
    } = Arguments::parse();
    let data_dir = match data_dir {
        Some(data_dir) => data_dir,
        None => default_data_dir()?,
    };
    let store = LocalEventStore::open(&data_dir).await?;
    if let Some(logical_session_id) = replay {
        return replay::run(&store, logical_session_id, after_seq.unwrap_or(0)).await;
    }

    let registry = registry.ok_or_else(|| anyhow!("registry argument is required"))?;
    let harness_id = harness.ok_or_else(|| anyhow!("harness argument is required"))?;
    let cwd = std::fs::canonicalize(&cwd)
        .with_context(|| format!("failed to resolve {}", cwd.display()))?;
    let registry = load_registry(&registry).await?;
    let harness = registry
        .harnesses
        .get(&harness_id)
        .ok_or_else(|| anyhow!("harness is not registered"))?;
    let wire_cwd = match harness {
        Harness::Stdio { .. } => cwd
            .to_str()
            .ok_or_else(|| anyhow!("session cwd is not valid UTF-8"))?
            .to_owned(),
        Harness::Remote { cwd, .. } => cwd.clone(),
    };
    let transport = connect(harness, &cwd).await?;
    let mut session = Session::open(Peer::new(transport), &wire_cwd).await?;
    let result = async {
        let logical_session_id = Uuid::new_v4();
        store.create(logical_session_id, &wire_cwd).await?;
        store
            .append(
                logical_session_id,
                Event::HarnessBound {
                    harness_id,
                    native_session_id: session.native_id.clone(),
                },
            )
            .await?;
        eprintln!("Session: {logical_session_id}");
        terminal::run(&mut session, &store, logical_session_id, prompt).await
    }
    .await;
    session.shutdown().await;
    result
}

fn default_data_dir() -> anyhow::Result<PathBuf> {
    dirs::state_dir()
        .or_else(dirs::data_local_dir)
        .map(|dir| dir.join("acpc"))
        .ok_or_else(|| anyhow!("no local state directory is available"))
}
