use std::borrow::Cow;
use std::sync::{Arc, Mutex as StdMutex};

use toasty_core::Schema;
use toasty_core::driver::operation::{Operation, RawSql, RawSqlRet};
use toasty_core::driver::{Capability, ConnectContext, Connection, Driver, ExecResponse};
use toasty_core::schema::Builder as SchemaBuilder;
use toasty_core::schema::db::{AppliedMigration, Migration};

#[derive(Debug, Clone)]
pub struct PragmaTurso {
    inner: toasty_driver_turso::Turso,
    degraded: Arc<StdMutex<Option<toasty_driver_turso::Turso>>>,
    journal_wal: bool,
    multiprocess_wal: bool,
}

impl PragmaTurso {
    pub fn file(path: &std::path::Path) -> Self {
        let multiprocess_wal = !cfg!(windows);
        Self {
            inner: toasty_driver_turso::Turso::file(path)
                .experimental_multiprocess_wal(multiprocess_wal),
            degraded: Arc::new(StdMutex::new(None)),
            journal_wal: true,
            multiprocess_wal,
        }
    }

    pub fn in_memory() -> Self {
        Self {
            inner: toasty_driver_turso::Turso::in_memory(),
            degraded: Arc::new(StdMutex::new(None)),
            journal_wal: false,
            multiprocess_wal: false,
        }
    }

    fn degraded_driver(&self) -> toasty_driver_turso::Turso {
        let mut guard = self.degraded.lock().unwrap_or_else(|err| err.into_inner());
        if let Some(driver) = guard.as_ref() {
            return driver.clone();
        }
        let driver = match self.inner.url() {
            url if url.as_ref() == ":memory:" => toasty_driver_turso::Turso::in_memory(),
            url => toasty_driver_turso::Turso::file(url.as_ref()),
        };
        *guard = Some(driver.clone());
        driver
    }
}

#[async_trait::async_trait]
impl Driver for PragmaTurso {
    fn url(&self) -> Cow<'_, str> {
        self.inner.url()
    }

    fn capability(&self) -> &'static Capability {
        self.inner.capability()
    }

    async fn connect(&self, cx: &ConnectContext) -> toasty_core::Result<Box<dyn Connection>> {
        let degraded = self
            .degraded
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .clone();
        if let Some(driver) = degraded {
            let inner = driver.connect(cx).await?;
            return self.wrap(inner).await;
        }
        let inner = match self.inner.connect(cx).await {
            Ok(inner) => inner,
            Err(error)
                if self.multiprocess_wal && super::open::unsupported_multiprocess_wal(&error) =>
            {
                self.degraded_driver().connect(cx).await?
            }
            Err(error) => return Err(error),
        };
        self.wrap(inner).await
    }

    fn max_connections(&self) -> Option<usize> {
        self.inner.max_connections()
    }

    async fn reset_db(&self) -> toasty_core::Result<()> {
        self.inner.reset_db().await
    }
}

impl PragmaTurso {
    async fn wrap(&self, inner: Box<dyn Connection>) -> toasty_core::Result<Box<dyn Connection>> {
        let mut connection = PragmaConnection {
            inner,
            schema: pragma_schema(self.inner.capability())?,
            journal_wal: self.journal_wal,
        };
        connection.apply_pragmas().await?;
        Ok(Box::new(connection))
    }
}

#[derive(Debug)]
struct PragmaConnection {
    inner: Box<dyn Connection>,
    schema: Arc<Schema>,
    journal_wal: bool,
}

impl PragmaConnection {
    async fn apply_pragmas(&mut self) -> toasty_core::Result<()> {
        let mut statements = vec![super::open::BUSY_TIMEOUT_SQL];
        if self.journal_wal {
            statements.push(super::open::JOURNAL_MODE_WAL_SQL);
            statements.push(journal_size_limit_pragma());
            statements.push(wal_autocheckpoint_pragma());
        }
        statements.push(super::open::SYNCHRONOUS_NORMAL_SQL);
        statements.push(super::open::FOREIGN_KEYS_ON_SQL);
        statements.push(super::open::AUTO_VACUUM_INCREMENTAL_SQL);
        for statement in statements {
            self.inner.exec(&self.schema, raw_query(statement)).await?;
        }
        Ok(())
    }
}

#[async_trait::async_trait]
impl Connection for PragmaConnection {
    async fn exec(
        &mut self,
        schema: &Arc<Schema>,
        plan: Operation,
    ) -> toasty_core::Result<ExecResponse> {
        self.inner.exec(schema, plan).await
    }

    fn is_valid(&self) -> bool {
        self.inner.is_valid()
    }

    async fn ping(&mut self) -> toasty_core::Result<()> {
        self.inner.ping().await
    }

    async fn push_schema(&mut self, schema: &Schema) -> toasty_core::Result<()> {
        self.inner.push_schema(schema).await
    }

    async fn applied_migrations(&mut self) -> toasty_core::Result<Vec<AppliedMigration>> {
        self.inner.applied_migrations().await
    }

    async fn apply_migration(
        &mut self,
        id: u64,
        name: &str,
        migration: &Migration,
    ) -> toasty_core::Result<()> {
        self.inner.apply_migration(id, name, migration).await
    }
}

fn journal_size_limit_pragma() -> &'static str {
    super::open::JOURNAL_SIZE_LIMIT_SQL
}

fn wal_autocheckpoint_pragma() -> &'static str {
    super::open::WAL_AUTOCHECKPOINT_SQL
}

fn raw_query(sql: &str) -> Operation {
    RawSql {
        sql: sql.to_owned(),
        params: Vec::new(),
        ret: RawSqlRet::Infer,
    }
    .into()
}

fn pragma_schema(capability: &Capability) -> toasty_core::Result<Arc<Schema>> {
    let app = toasty_core::schema::app::Schema {
        models: Default::default(),
    };
    Ok(Arc::new(SchemaBuilder::new().build(app, capability)?))
}
