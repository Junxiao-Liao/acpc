use std::path::Path;

use crate::hosted_runtime::HostedRuntime;

pub async fn check(path: &Path) -> anyhow::Result<()> {
    HostedRuntime::open(path)
        .await?
        .start()
        .await?
        .shutdown()
        .await;
    Ok(())
}
