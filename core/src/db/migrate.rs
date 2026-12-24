use std::path::Path;
use std::time::Duration;

use anyhow::{Context, bail, ensure};
use rust_i18n::t;
use toasty_core::driver::operation::TransactionMode;

use super::strings::*;

pub struct MigrationPlan {
    pub version: i64,
    pub label: &'static str,
    pub steps: &'static [MigrationStep],
}

pub struct MigrationStep {
    pub from_version: i64,
    pub ddl: &'static [&'static str],
    pub legacy_columns: &'static [LegacyColumn],
}

pub struct LegacyColumn {
    pub table: &'static str,
    pub column: &'static str,
    pub alteration: &'static str,
}

#[async_trait::async_trait]
trait MigrationExecutor {
    async fn user_version(&mut self) -> anyhow::Result<i64>;
    async fn execute_sql(&mut self, sql: &str) -> anyhow::Result<()>;
    async fn set_user_version(&mut self, version: i64) -> anyhow::Result<()>;
    async fn column_exists(&mut self, table: &str, column: &str) -> anyhow::Result<bool>;
}

struct TursoMigrationExecutor<'a> {
    connection: &'a turso::Connection,
}

#[async_trait::async_trait]
impl MigrationExecutor for TursoMigrationExecutor<'_> {
    async fn user_version(&mut self) -> anyhow::Result<i64> {
        let mut rows = self
            .connection
            .query("PRAGMA user_version", ())
            .await
            .context(t!(SCHEMA_VERSION_READ_FAILED).to_string())?;
        let Some(row) = rows.next().await? else {
            return Ok(0);
        };
        Ok(row.get(0)?)
    }

    async fn execute_sql(&mut self, sql: &str) -> anyhow::Result<()> {
        self.connection.execute(sql, ()).await?;
        Ok(())
    }

    async fn set_user_version(&mut self, version: i64) -> anyhow::Result<()> {
        self.connection
            .pragma_update("user_version", version)
            .await?;
        Ok(())
    }

    async fn column_exists(&mut self, table: &str, column: &str) -> anyhow::Result<bool> {
        let mut rows = self
            .connection
            .query(format!("PRAGMA table_info({table})"), ())
            .await?;
        while let Some(row) = rows.next().await? {
            let name: String = row.get(1)?;
            if name == column {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

struct ToastyMigrationExecutor<'a> {
    executor: &'a mut dyn toasty::Executor,
}

#[async_trait::async_trait]
impl MigrationExecutor for ToastyMigrationExecutor<'_> {
    async fn user_version(&mut self) -> anyhow::Result<i64> {
        read_user_version(&mut *self.executor).await
    }

    async fn execute_sql(&mut self, sql: &str) -> anyhow::Result<()> {
        toasty::sql::statement(sql.to_owned())
            .exec(&mut *self.executor)
            .await?;
        Ok(())
    }

    async fn set_user_version(&mut self, version: i64) -> anyhow::Result<()> {
        self.execute_sql(&format!("PRAGMA user_version = {version}"))
            .await
    }

    async fn column_exists(&mut self, table: &str, column: &str) -> anyhow::Result<bool> {
        let rows = toasty::sql::query(format!("PRAGMA table_info({table})"))
            .exec(&mut *self.executor)
            .await?;
        Ok(rows.iter().any(|row| {
            row.as_record()
                .and_then(|record| record.fields.get(1))
                .and_then(value_as_string)
                .is_some_and(|name| name == column)
        }))
    }
}

pub async fn migrate_file(path: &Path, plan: &MigrationPlan) -> anyhow::Result<()> {
    let mut attempt = 0u32;
    loop {
        match migrate_file_once(path, plan).await {
            Ok(()) => return Ok(()),
            Err(error) if transient_migration_error(&error) && attempt < 20 => {
                attempt += 1;
                tokio::time::sleep(super::connect::retry_delay(attempt)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

async fn migrate_file_once(path: &Path, plan: &MigrationPlan) -> anyhow::Result<()> {
    validate_plan(plan)?;
    let path_text = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!(t!(DATABASE_PATH_NOT_UTF8).to_string()))?;
    let database = match turso::Builder::new_local(path_text)
        .experimental_multiprocess_wal(true)
        .build()
        .await
    {
        Ok(database) => database,
        Err(error)
            if error
                .to_string()
                .contains("experimental multiprocess WAL is not supported") =>
        {
            turso::Builder::new_local(path_text).build().await?
        }
        Err(error) => return Err(error.into()),
    };
    let mut connection = database.connect()?;
    connection.busy_timeout(Duration::from_secs(5))?;
    connection.pragma_update("journal_mode", "'WAL'").await?;
    connection.pragma_update("synchronous", "NORMAL").await?;
    connection.pragma_update("foreign_keys", "ON").await?;
    let version = {
        let mut executor = TursoMigrationExecutor {
            connection: &connection,
        };
        executor.user_version().await?
    };
    ensure_supported(plan, version)?;
    if version == plan.version {
        return Ok(());
    }
    connection.set_transaction_behavior(turso::transaction::TransactionBehavior::Immediate);
    let transaction = connection
        .transaction()
        .await
        .with_context(|| t!(MIGRATION_BEGIN_FAILED, label = plan.label).to_string())?;
    let inner_version = {
        let mut executor = TursoMigrationExecutor {
            connection: &transaction,
        };
        executor.user_version().await?
    };
    if inner_version != version {
        transaction.rollback().await.ok();
        bail!(t!(SCHEMA_VERSION_CHANGED_CONCURRENTLY, label = plan.label).to_string());
    }
    ensure_supported(plan, inner_version)?;
    if inner_version == plan.version {
        transaction.rollback().await.ok();
        return Ok(());
    }
    {
        let mut executor = TursoMigrationExecutor {
            connection: &transaction,
        };
        apply_migration_steps(&mut executor, plan, inner_version).await?;
    }
    transaction
        .commit()
        .await
        .with_context(|| t!(MIGRATION_COMMIT_FAILED, label = plan.label).to_string())?;
    Ok(())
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
                tokio::time::sleep(super::connect::retry_delay(attempt)).await;
            }
            Err(error) => return Err(error),
        }
    }
}

async fn migrate_once(db: &mut toasty::Db, plan: &MigrationPlan) -> anyhow::Result<()> {
    validate_plan(plan)?;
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
        .with_context(|| t!(MIGRATION_BEGIN_FAILED, label = plan.label).to_string())?;
    let inner_version = read_user_version(&mut transaction).await?;
    if inner_version != version {
        transaction.rollback().await.ok();
        bail!(t!(SCHEMA_VERSION_CHANGED_CONCURRENTLY, label = plan.label).to_string());
    }
    ensure_supported(plan, inner_version)?;
    if inner_version == plan.version {
        transaction.rollback().await.ok();
        return Ok(());
    }
    {
        let mut executor = ToastyMigrationExecutor {
            executor: &mut transaction,
        };
        apply_migration_steps(&mut executor, plan, inner_version).await?;
    }
    transaction
        .commit()
        .await
        .with_context(|| t!(MIGRATION_COMMIT_FAILED, label = plan.label).to_string())?;
    Ok(())
}

async fn apply_migration_steps(
    executor: &mut dyn MigrationExecutor,
    plan: &MigrationPlan,
    starting_version: i64,
) -> anyhow::Result<()> {
    let mut current = starting_version;
    while current < plan.version {
        let step = plan
            .steps
            .iter()
            .find(|step| step.from_version == current)
            .ok_or_else(|| {
                anyhow::anyhow!(
                    t!(
                        SCHEMA_VERSION_CANNOT_MIGRATE,
                        label = plan.label,
                        from_version = current,
                        to_version = plan.version
                    )
                    .to_string()
                )
            })?;
        let to_version = current + 1;
        for statement in step.ddl {
            executor.execute_sql(statement).await.with_context(|| {
                t!(
                    MIGRATION_STEP_FAILED,
                    label = plan.label,
                    from_version = current,
                    to_version = to_version
                )
                .to_string()
            })?;
        }
        for legacy in step.legacy_columns {
            ensure_column(executor, legacy).await.with_context(|| {
                t!(
                    MIGRATION_STEP_FAILED,
                    label = plan.label,
                    from_version = current,
                    to_version = to_version
                )
                .to_string()
            })?;
        }
        executor.set_user_version(to_version).await.with_context(|| {
            t!(
                SCHEMA_VERSION_STAMP_FAILED,
                label = plan.label,
                version = to_version
            )
            .to_string()
        })?;
        current = to_version;
    }
    Ok(())
}

async fn ensure_column(
    executor: &mut dyn MigrationExecutor,
    legacy: &LegacyColumn,
) -> anyhow::Result<()> {
    if executor
        .column_exists(legacy.table, legacy.column)
        .await?
    {
        return Ok(());
    }
    if let Err(error) = executor.execute_sql(legacy.alteration).await
        && !executor
            .column_exists(legacy.table, legacy.column)
            .await?
    {
        return Err(error);
    }
    ensure!(
        executor
            .column_exists(legacy.table, legacy.column)
            .await?,
        t!(
            COLUMN_ADD_FAILED,
            table = legacy.table,
            column = legacy.column
        )
        .to_string()
    );
    Ok(())
}

fn validate_plan(plan: &MigrationPlan) -> anyhow::Result<()> {
    ensure!(
        plan.version >= 0,
        t!(SCHEMA_VERSION_NEGATIVE, label = plan.label).to_string()
    );
    let mut expected = 0i64;
    for step in plan.steps {
        ensure!(
            step.from_version == expected,
            t!(
                MIGRATION_CHAIN_NOT_CONTIGUOUS,
                label = plan.label,
                version = expected
            )
            .to_string()
        );
        expected += 1;
    }
    ensure!(
        expected == plan.version,
        t!(
            MIGRATION_CHAIN_MISMATCH,
            label = plan.label,
            actual = expected,
            expected = plan.version
        )
        .to_string()
    );
    Ok(())
}

fn ensure_supported(plan: &MigrationPlan, version: i64) -> anyhow::Result<()> {
    ensure!(
        version <= plan.version,
        t!(
            SCHEMA_VERSION_NEWER,
            label = plan.label,
            actual = version,
            supported = plan.version
        )
        .to_string()
    );
    Ok(())
}

pub async fn read_user_version(executor: &mut dyn toasty::Executor) -> anyhow::Result<i64> {
    let rows = toasty::sql::query("PRAGMA user_version")
        .exec(executor)
        .await
        .context(t!(SCHEMA_VERSION_READ_FAILED).to_string())?;
    let version = rows
        .first()
        .and_then(record_field)
        .and_then(value_as_i64)
        .unwrap_or(0);
    Ok(version)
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
