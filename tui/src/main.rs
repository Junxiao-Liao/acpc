mod arguments;
mod terminal;

use anyhow::{Context, anyhow};
use arguments::Arguments;
use clap::Parser;

use acpc_core::connect;
use acpc_core::peer::Peer;
use acpc_core::registry::Harness;
use acpc_core::registry_file::load_registry;
use acpc_core::session::Session;

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    let arguments = Arguments::parse();
    let cwd = std::fs::canonicalize(&arguments.cwd)
        .with_context(|| format!("failed to resolve {}", arguments.cwd.display()))?;
    let registry = load_registry(&arguments.registry).await?;
    let harness = registry
        .harnesses
        .get(&arguments.harness)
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
    let result = terminal::run(&mut session, arguments.prompt).await;
    session.shutdown().await;
    result
}
