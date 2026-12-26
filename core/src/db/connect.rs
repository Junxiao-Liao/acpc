use std::path::Path;

use anyhow::Context;

use super::driver::PragmaTurso;
use super::migrate::{MigrationPlan, migrate_file};
use super::open::RetriesWhileInUse;
pub(crate) use super::open::{retry_delay, storage_error, storage_error_cause};
use super::opening::{forget_unused_coordination, lock_opening};

pub async fn open_file(
    path: &Path,
    plan: &MigrationPlan,
    models: toasty::ModelSet,
) -> anyhow::Result<toasty::Db> {
    let _opening = lock_opening(path).await?;
    forget_unused_coordination(path)?;
    migrate_file(path, plan).await?;
    connect(PragmaTurso::file(path), models)
        .await
        .with_context(|| format!("failed to open database {}", path.display()))
}

pub async fn connect_memory(models: toasty::ModelSet) -> anyhow::Result<toasty::Db> {
    connect(PragmaTurso::in_memory(), models).await
}

async fn connect(driver: PragmaTurso, models: toasty::ModelSet) -> anyhow::Result<toasty::Db> {
    let mut retries = RetriesWhileInUse::default();
    loop {
        let connected = build(driver.clone(), models.clone()).await;
        match retries.delay_after(&connected) {
            Some(delay) => tokio::time::sleep(delay).await,
            None => return connected,
        }
    }
}

async fn build(driver: PragmaTurso, models: toasty::ModelSet) -> anyhow::Result<toasty::Db> {
    let mut db = toasty::Db::builder()
        .models(models)
        .build(driver)
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    toasty::sql::query("SELECT 1")
        .exec(&mut db)
        .await
        .map_err(|error| anyhow::anyhow!(error.to_string()))?;
    Ok(db)
}
