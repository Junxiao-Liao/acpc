mod arguments;
mod terminal;

use anyhow::{Context, anyhow};
use arguments::Arguments;
use clap::Parser;

use acpc_core::peer::Peer;
use acpc_core::registry_file::load_registry;
use acpc_core::session::Session;
use acpc_core::stdio::connect_stdio;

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
    let transport = connect_stdio(harness, &cwd)?;
    let mut session = Session::open(Peer::new(transport), &cwd).await?;
    let result = terminal::run(&mut session, arguments.prompt).await;
    session.shutdown().await;
    result
}
