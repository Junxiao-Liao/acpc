mod arguments;
mod launch_session;
mod native_session;
mod orchestration_output;
mod replay;
mod session_output;
mod terminal;
mod terminal_approvals;
mod terminal_form;
mod terminal_input;
mod terminal_session;
mod terminal_text;

use std::path::PathBuf;

use anyhow::anyhow;
use arguments::Arguments;
use clap::Parser;
use launch_session::{LaunchInput, canonical_cwd};
use terminal_session::TerminalSessionContext;

use acpc_core::NativeConnection;
use acpc_core::connect;
use acpc_core::local_events::LocalEventStore;
use acpc_core::peer::Peer;
use acpc_core::registry_file::RegistrySource;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let Arguments {
        registry,
        harness,
        cwd,
        prompt,
        worker,
        middle,
        allow_automated_workers,
        list_native,
        import_native,
        resume,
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
    let registry_source = RegistrySource::open(&registry_path).await?;
    let registry = registry_source.snapshot().await;

    if list_native {
        let harness_id = harness
            .as_deref()
            .ok_or_else(|| anyhow!("harness argument is required"))?;
        let cwd = canonical_cwd(cwd.as_deref())?;
        let harness = registry.harness(harness_id)?;
        let wire_cwd = harness.wire_cwd(&cwd)?.to_owned();
        let transport = connect(harness, &cwd).await?;
        let mut connection = NativeConnection::open(Peer::new(transport)).await?;
        let listed = connection.list_sessions(&wire_cwd).await;
        connection.shutdown().await;
        let sessions = listed?;
        return native_session::write_native_list(&sessions);
    }

    if let Some(worker_id) = worker.as_deref() {
        if !allow_automated_workers {
            return Err(anyhow!(
                "automated workers require --allow-automated-workers"
            ));
        }
        registry.harness(worker_id)?;
        if let Some(middle_id) = middle.as_deref() {
            registry.harness(middle_id)?;
        }
        eprintln!(
            "Automated downstream agents may be restricted by their provider terms. Use only authorized credentials."
        );
    }

    let data_dir = resolve_data_dir(data_dir)?;
    let store = LocalEventStore::open(&data_dir).await?;
    let launched = launch_session::start(LaunchInput {
        registry: registry.as_ref(),
        store: &store,
        cwd: cwd.as_deref(),
        harness_id: harness.as_deref(),
        import_native: import_native.as_deref(),
        resume,
        forms: prompt.is_none(),
    })
    .await?;
    let _session_lease = launched.session_lease;
    let mut session = launched.session;
    let logical_session_id = launched.logical_session_id;
    eprintln!("Session: {logical_session_id}");
    let result = async {
        let mut current_harness = launched.harness_id;
        let mut context = TerminalSessionContext {
            registry: &registry_source,
            local_cwd: &launched.local_cwd,
            current_harness: &mut current_harness,
            current_is_local: launched.current_is_local,
        };
        terminal::run(
            &mut session,
            &store,
            logical_session_id,
            prompt,
            worker.as_deref().map(|worker| (worker, middle.as_deref())),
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
