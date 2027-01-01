use anyhow::{Context, ensure};
use rust_i18n::t;
use toasty_core::driver::operation::TransactionMode;

use super::failures::RetriesWhileInUse;
use super::strings::{
    COLUMN_ADD_FAILED, MIGRATION_BEGIN_FAILED, MIGRATION_CHAIN_MISMATCH,
    MIGRATION_CHAIN_NOT_CONTIGUOUS, MIGRATION_COMMIT_FAILED, MIGRATION_STEP_FAILED,
    SCHEMA_VERSION_CANNOT_MIGRATE, SCHEMA_VERSION_NEGATIVE, SCHEMA_VERSION_NEWER,
    SCHEMA_VERSION_READ_FAILED, SCHEMA_VERSION_STAMP_FAILED,
};

pub struct MigrationPlan {
    pub version: i64,
    pub label: &'static str,
    pub steps: &'static [MigrationStep],
}

pub struct MigrationStep {
    pub from_version: i64,
    pub ddl: &'static [&'static str],
    pub legacy_columns: &'static [LegacyColumn],
    pub backfills: &'static [&'static str],
}

pub struct LegacyColumn {
    pub table: &'static str,
    pub column: &'static str,
    pub alteration: &'static str,
}

pub async fn ensure_schema_version(
    db: &mut toasty::Db,
    plan: &MigrationPlan,
) -> anyhow::Result<()> {
    let mut retries = RetriesWhileInUse::default();
    loop {
        let migrated = migrate_once(db, plan).await;
        match retries.delay_after(&migrated) {
            Some(delay) => tokio::time::sleep(delay).await,
            None => return migrated,
        }
    }
}

pub(super) async fn migrate_once(db: &mut toasty::Db, plan: &MigrationPlan) -> anyhow::Result<()> {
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
    let version = read_user_version(&mut transaction).await?;
    ensure_supported(plan, version)?;
    apply_migration_steps(&mut transaction, plan, version).await?;
    transaction
        .commit()
        .await
        .with_context(|| t!(MIGRATION_COMMIT_FAILED, label = plan.label).to_string())?;
    Ok(())
}

async fn apply_migration_steps(
    executor: &mut dyn toasty::Executor,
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
        apply_step(executor, step).await.with_context(|| {
            t!(
                MIGRATION_STEP_FAILED,
                label = plan.label,
                from_version = current,
                to_version = to_version
            )
            .to_string()
        })?;
        execute(executor, &format!("PRAGMA user_version = {to_version}"))
            .await
            .with_context(|| {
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

async fn apply_step(
    executor: &mut dyn toasty::Executor,
    step: &MigrationStep,
) -> anyhow::Result<()> {
    for statement in step.ddl {
        execute(executor, statement).await?;
    }
    for legacy in step.legacy_columns {
        ensure_column(executor, legacy).await?;
    }
    for statement in step.backfills {
        execute(executor, statement).await?;
    }
    Ok(())
}

async fn execute(executor: &mut dyn toasty::Executor, sql: &str) -> anyhow::Result<()> {
    toasty::sql::statement(sql.to_owned())
        .exec(executor)
        .await?;
    Ok(())
}

async fn column_exists(
    executor: &mut dyn toasty::Executor,
    table: &str,
    column: &str,
) -> anyhow::Result<bool> {
    let rows = toasty::sql::query("SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2")
        .bind(table)
        .bind(column)
        .exec(executor)
        .await?;
    Ok(rows
        .first()
        .and_then(record_field)
        .and_then(value_as_i64)
        .is_some_and(|count| count > 0))
}

async fn ensure_column(
    executor: &mut dyn toasty::Executor,
    legacy: &LegacyColumn,
) -> anyhow::Result<()> {
    if column_exists(executor, legacy.table, legacy.column).await? {
        return Ok(());
    }
    if let Err(error) = execute(executor, legacy.alteration).await
        && !column_exists(executor, legacy.table, legacy.column).await?
    {
        return Err(error);
    }
    ensure!(
        column_exists(executor, legacy.table, legacy.column).await?,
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
    let record = row.as_record()?;
    record.fields.first()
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
