use std::borrow::Cow;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use toasty_core::driver::operation::Operation;
use toasty_core::driver::{Capability, ConnectContext, Connection, Driver, ExecResponse};
use toasty_core::schema::db::{AppliedMigration, Migration};
use toasty_core::{Error, Result, Schema};
use toasty_driver_sqlite::{JournalMode, Sqlite, Synchronous};
use tokio::runtime::Handle;
use tokio::task::spawn_blocking;

const WAIT_FOR_OTHER_PROGRAMS: Duration = Duration::from_secs(5);
const JOURNAL_SIZE_LIMIT_BYTES: &str = "8388608";
const WAL_AUTOCHECKPOINT_PAGES: &str = "1000";

#[derive(Debug)]
pub(super) struct SqliteOnBlockingThreads {
    sqlite: Arc<Sqlite>,
    _older_versions_kept_out: Option<File>,
}

impl SqliteOnBlockingThreads {
    pub(super) fn file(path: &Path, older_versions_kept_out: File) -> Self {
        let sqlite = Sqlite::open(path)
            .journal_mode(JournalMode::Wal)
            .pragma("journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES)
            .pragma("wal_autocheckpoint", WAL_AUTOCHECKPOINT_PAGES);
        Self::new(sqlite, Some(older_versions_kept_out))
    }

    pub(super) fn in_memory() -> Self {
        Self::new(Sqlite::in_memory(), None)
    }

    fn new(sqlite: Sqlite, older_versions_kept_out: Option<File>) -> Self {
        let sqlite = sqlite
            .busy_timeout(WAIT_FOR_OTHER_PROGRAMS)
            .foreign_keys(true)
            .synchronous(Synchronous::Normal);
        Self {
            sqlite: Arc::new(sqlite),
            _older_versions_kept_out: older_versions_kept_out,
        }
    }
}

#[async_trait::async_trait]
impl Driver for SqliteOnBlockingThreads {
    fn url(&self) -> Cow<'_, str> {
        self.sqlite.url()
    }

    fn capability(&self) -> &'static Capability {
        self.sqlite.capability()
    }

    async fn connect(&self, context: &ConnectContext) -> Result<Box<dyn Connection>> {
        let sqlite = Arc::clone(&self.sqlite);
        let context = context.clone();
        let runtime = Handle::current();
        let connection = spawn_blocking(move || runtime.block_on(sqlite.connect(&context)))
            .await
            .map_err(Error::driver_operation_failed)??;
        Ok(Box::new(ConnectionOnBlockingThreads {
            connection: Some(connection),
        }))
    }

    fn max_connections(&self) -> Option<usize> {
        self.sqlite.max_connections()
    }

    async fn reset_db(&self) -> Result<()> {
        self.sqlite.reset_db().await
    }
}

#[derive(Debug)]
struct ConnectionOnBlockingThreads {
    connection: Option<Box<dyn Connection>>,
}

impl ConnectionOnBlockingThreads {
    fn idle(&mut self) -> Result<&mut Box<dyn Connection>> {
        self.connection.as_mut().ok_or_else(connection_lost)
    }
}

fn connection_lost() -> Error {
    Error::connection_lost(std::io::Error::from(std::io::ErrorKind::NotConnected))
}

#[async_trait::async_trait]
impl Connection for ConnectionOnBlockingThreads {
    async fn exec(&mut self, schema: &Arc<Schema>, operation: Operation) -> Result<ExecResponse> {
        let mut connection = self.connection.take().ok_or_else(connection_lost)?;
        let schema = Arc::clone(schema);
        let runtime = Handle::current();
        let (connection, response) = spawn_blocking(move || {
            let response = runtime.block_on(connection.exec(&schema, operation));
            (connection, response)
        })
        .await
        .map_err(Error::connection_lost)?;
        self.connection = Some(connection);
        response
    }

    fn is_valid(&self) -> bool {
        self.connection
            .as_ref()
            .is_some_and(|connection| connection.is_valid())
    }

    async fn push_schema(&mut self, schema: &Schema) -> Result<()> {
        self.idle()?.push_schema(schema).await
    }

    async fn applied_migrations(&mut self) -> Result<Vec<AppliedMigration>> {
        self.idle()?.applied_migrations().await
    }

    async fn apply_migration(&mut self, id: u64, name: &str, migration: &Migration) -> Result<()> {
        self.idle()?.apply_migration(id, name, migration).await
    }
}
