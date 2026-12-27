use std::path::Path;

use anyhow::Context;

use super::driver::SqliteOnBlockingThreads;
use super::failures::RetriesWhileInUse;
use super::migrate::{MigrationPlan, ensure_schema_version};
use super::older_versions::keep_out_older_versions;

pub async fn open_file(
    path: &Path,
    plan: &MigrationPlan,
    models: toasty::ModelSet,
) -> anyhow::Result<toasty::Db> {
    let mut retries = RetriesWhileInUse::default();
    loop {
        let opened = open_once(path, plan, models.clone()).await;
        match retries.delay_after(&opened) {
            Some(delay) => tokio::time::sleep(delay).await,
            None => return opened,
        }
    }
}

async fn open_once(
    path: &Path,
    plan: &MigrationPlan,
    models: toasty::ModelSet,
) -> anyhow::Result<toasty::Db> {
    let older_versions_kept_out = keep_out_older_versions(path).await?;
    let driver = SqliteOnBlockingThreads::file(path, older_versions_kept_out);
    let mut db = connect(driver, models)
        .await
        .with_context(|| format!("failed to open database {}", path.display()))?;
    ensure_schema_version(&mut db, plan).await?;
    Ok(db)
}

pub async fn connect_memory(models: toasty::ModelSet) -> anyhow::Result<toasty::Db> {
    connect(SqliteOnBlockingThreads::in_memory(), models).await
}

async fn connect(
    driver: SqliteOnBlockingThreads,
    models: toasty::ModelSet,
) -> anyhow::Result<toasty::Db> {
    let mut db = toasty::Db::builder().models(models).build(driver).await?;
    toasty::sql::query("SELECT 1").exec(&mut db).await?;
    Ok(db)
}
