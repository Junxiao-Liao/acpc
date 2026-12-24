use std::path::Path;

use anyhow::Context;

use super::driver::PragmaTurso;
pub(crate) use super::open::{retry_delay, transient_sqlite_error};

pub async fn connect_file(path: &Path, models: toasty::ModelSet) -> anyhow::Result<toasty::Db> {
    let driver = PragmaTurso::file(path);
    connect_with_retry(driver, models, path).await
}

pub async fn connect_memory(models: toasty::ModelSet) -> anyhow::Result<toasty::Db> {
    let driver = PragmaTurso::in_memory();
    let mut attempt = 0u32;
    loop {
        let result = build(driver.clone(), models.clone()).await;
        match result {
            Ok(db) => return Ok(db),
            Err(error) if transient_sqlite_error(&error) && attempt < 20 => {
                attempt += 1;
                tokio::time::sleep(retry_delay(attempt)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

async fn connect_with_retry(
    driver: PragmaTurso,
    models: toasty::ModelSet,
    path: &Path,
) -> anyhow::Result<toasty::Db> {
    let mut attempt = 0u32;
    loop {
        let result = build(driver.clone(), models.clone()).await;
        match result {
            Ok(db) => return Ok(db),
            Err(error) if transient_sqlite_error(&error) && attempt < 20 => {
                attempt += 1;
                tokio::time::sleep(retry_delay(attempt)).await;
            }
            Err(error) => {
                return Err(error)
                    .with_context(|| format!("failed to open database {}", path.display()));
            }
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

