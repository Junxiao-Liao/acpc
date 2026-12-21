use anyhow::{Context, bail, ensure};
use toasty_core::driver::operation::TransactionMode;

pub struct MigrationPlan {
    pub version: i64,
    pub label: &'static str,
    pub fresh_ddl: &'static [&'static str],
    pub legacy_columns: &'static [LegacyColumn],
}

pub struct LegacyColumn {
    pub table: &'static str,
    pub column: &'static str,
    pub alteration: &'static str,
}

pub async fn read_user_version(executor: &mut dyn toasty::Executor) -> anyhow::Result<i64> {
    let rows = toasty::sql::query("PRAGMA user_version")
        .exec(executor)
        .await
        .context("failed to read database schema version")?;
    let version = rows
        .first()
        .and_then(record_field)
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(version)
}

pub async fn ensure_schema_version(
    db: &mut toasty::Db,
    plan: &MigrationPlan,
) -> anyhow::Result<()> {
    let mut attempt = 0u32;
    loop {
        match migrate_once(db, plan).await {
            Ok(()) => return Ok(()),
            Err(error) if transient_migration_error(&error) && attempt < 20 => {
                attempt += 1;
                tokio::time::sleep(retry_delay(attempt)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

async fn migrate_once(db: &mut toasty::Db, plan: &MigrationPlan) -> anyhow::Result<()> {
    let version = read_user_version(&mut *db).await?;
    ensure_supported(plan, version)?;
    if version == plan.version {
        return Ok(());
    }
    let mut transaction = db
        .transaction_builder()
        .mode(TransactionMode::Immediate)
        .begin()
        .await
        .with_context(|| format!("failed to begin {} schema migration", plan.label))?;
    let inner_version = read_user_version(&mut transaction).await?;
    if inner_version != version {
        transaction.rollback().await.ok();
        bail!("{} schema version changed concurrently", plan.label);
    }
    ensure_supported(plan, inner_version)?;
    if inner_version == plan.version {
        transaction.rollback().await.ok();
        return Ok(());
    }
    if inner_version == 0 {
        for statement in plan.fresh_ddl {
            toasty::sql::statement(*statement)
                .exec(&mut transaction)
                .await
                .with_context(|| format!("{} schema migration failed", plan.label))?;
        }
        for legacy in plan.legacy_columns {
            ensure_column(&mut transaction, legacy)
                .await
                .with_context(|| format!("{} schema migration failed", plan.label))?;
        }
    } else {
        transaction.rollback().await.ok();
        bail!(
            "{} schema version {inner_version} cannot be migrated to version {}",
            plan.label,
            plan.version
        );
    }
    toasty::sql::statement(format!("PRAGMA user_version = {}", plan.version))
        .exec(&mut transaction)
        .await
        .with_context(|| format!("failed to stamp {} schema version", plan.label))?;
    transaction
        .commit()
        .await
        .with_context(|| format!("failed to commit {} schema migration", plan.label))?;
    Ok(())
}

fn ensure_supported(plan: &MigrationPlan, version: i64) -> anyhow::Result<()> {
    ensure!(
        version <= plan.version,
        "{} schema version {version} is newer than supported version {}; upgrade acpc",
        plan.label,
        plan.version
    );
    Ok(())
}

async fn ensure_column(
    executor: &mut dyn toasty::Executor,
    legacy: &LegacyColumn,
) -> anyhow::Result<()> {
    if column_exists(executor, legacy.table, legacy.column).await? {
        return Ok(());
    }
    toasty::sql::statement(legacy.alteration)
        .exec(executor)
        .await?;
    ensure!(
        column_exists(executor, legacy.table, legacy.column).await?,
        "failed to add {}.{} column",
        legacy.table,
        legacy.column
    );
    Ok(())
}

pub async fn column_exists(
    executor: &mut dyn toasty::Executor,
    table: &str,
    column: &str,
) -> anyhow::Result<bool> {
    let rows = toasty::sql::query(format!("PRAGMA table_info({table})"))
        .exec(executor)
        .await?;
    for row in &rows {
        let name = row
            .as_record()
            .and_then(|record| record.fields.get(1))
            .and_then(value_as_string);
        if name.as_deref() == Some(column) {
            return Ok(true);
        }
    }
    Ok(false)
}

pub async fn table_exists(
    executor: &mut dyn toasty::Executor,
    table: &str,
) -> anyhow::Result<bool> {
    let rows =
        toasty::sql::query("SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1")
            .bind(table)
            .exec(executor)
            .await?;
    let count = rows
        .first()
        .and_then(record_field)
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(count > 0)
}

fn record_field(row: &toasty::stmt::Value) -> Option<&toasty::stmt::Value> {
    row.as_record().and_then(|record| record.fields.first())
}

pub fn value_as_i64(value: &toasty::stmt::Value) -> Option<i64> {
    match value {
        toasty::stmt::Value::I8(value) => Some(i64::from(*value)),
        toasty::stmt::Value::I16(value) => Some(i64::from(*value)),
        toasty::stmt::Value::I32(value) => Some(i64::from(*value)),
        toasty::stmt::Value::I64(value) => Some(*value),
        toasty::stmt::Value::U8(value) => Some(i64::from(*value)),
        toasty::stmt::Value::U16(value) => Some(i64::from(*value)),
        toasty::stmt::Value::U32(value) => Some(i64::from(*value)),
        toasty::stmt::Value::U64(value) => i64::try_from(*value).ok(),
        _ => None,
    }
}

pub fn value_as_string(value: &toasty::stmt::Value) -> Option<String> {
    match value {
        toasty::stmt::Value::String(value) => Some(value.clone()),
        _ => None,
    }
}

fn transient_migration_error(error: &anyhow::Error) -> bool {
    let message = format!("{error:#}").to_ascii_lowercase();
    [
        "lock",
        "busy",
        "snapshot",
        "shared wal coordination",
        "changed concurrently",
    ]
    .iter()
    .any(|part| message.contains(part))
}

fn retry_delay(attempt: u32) -> std::time::Duration {
    let jitter = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.subsec_nanos() % 17)
        .unwrap_or(0);
    std::time::Duration::from_millis(u64::from(attempt.min(8)) * 15 + u64::from(jitter))
}
