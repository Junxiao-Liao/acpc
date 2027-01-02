use std::path::PathBuf;
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};

use rusqlite::OpenFlags;
use rusqlite::config::DbConfig;
use toasty_core::driver::operation::Operation;
use toasty_core::driver::{ConnectContext, Connection, Driver, ExecResponse};
use toasty_core::schema::app;
use toasty_core::schema::db::{AppliedMigration, Migration};
use toasty_core::{Error, Result, Schema};
use toasty_driver_sqlite::Sqlite;
use tokio::runtime::Handle;
use tokio::sync::{mpsc, oneshot};

const THREAD_NAME: &str = "database";

type Reply<T> = oneshot::Sender<Result<T>>;

enum Request {
    Execute(Arc<Schema>, Box<Operation>, Reply<ExecResponse>),
    PushSchema(Box<Schema>, Reply<()>),
    AppliedMigrations(Reply<Vec<AppliedMigration>>),
    ApplyMigration(u64, String, Migration, Reply<()>),
}

#[derive(Clone, Debug)]
pub(super) enum WhenClosed {
    MoveWrittenPagesIntoTheDatabase,
    LeaveWrittenPagesBeside(PathBuf),
}

#[derive(Debug)]
pub(super) struct ConnectionOnOwnThread {
    requests: Option<mpsc::UnboundedSender<Request>>,
    thread: Option<JoinHandle<()>>,
    reply_expected: bool,
}

pub(super) async fn connect_on_own_thread(
    sqlite: Arc<Sqlite>,
    context: ConnectContext,
    when_closed: WhenClosed,
) -> Result<ConnectionOnOwnThread> {
    let runtime = Handle::current();
    let (requests, received) = mpsc::unbounded_channel();
    let (connected, connection) = oneshot::channel();
    let thread = Builder::new()
        .name(THREAD_NAME.to_owned())
        .spawn(move || match runtime.block_on(sqlite.connect(&context)) {
            Ok(mut connection) => {
                if connected.send(Ok(())).is_ok() {
                    answer_requests(&runtime, connection.as_mut(), received);
                }
                close(connection, when_closed);
            }
            Err(error) => drop(connected.send(Err(error))),
        })
        .map_err(Error::driver_operation_failed)?;
    connection.await.map_err(Error::connection_lost)??;
    Ok(ConnectionOnOwnThread {
        requests: Some(requests),
        thread: Some(thread),
        reply_expected: false,
    })
}

fn answer_requests(
    runtime: &Handle,
    connection: &mut dyn Connection,
    mut received: mpsc::UnboundedReceiver<Request>,
) {
    while let Some(request) = received.blocking_recv() {
        match request {
            Request::Execute(schema, operation, reply) => {
                drop(reply.send(runtime.block_on(connection.exec(&schema, *operation))));
            }
            Request::PushSchema(schema, reply) => {
                drop(reply.send(runtime.block_on(connection.push_schema(&schema))));
            }
            Request::AppliedMigrations(reply) => {
                drop(reply.send(runtime.block_on(connection.applied_migrations())));
            }
            Request::ApplyMigration(id, name, migration, reply) => {
                let applied = connection.apply_migration(id, &name, &migration);
                drop(reply.send(runtime.block_on(applied)));
            }
        }
    }
}

fn close(connection: Box<dyn Connection>, when_closed: WhenClosed) {
    let closes_later = match when_closed {
        WhenClosed::MoveWrittenPagesIntoTheDatabase => None,
        WhenClosed::LeaveWrittenPagesBeside(database) => {
            connection_without_checkpoint(database).ok()
        }
    };
    drop(connection);
    drop(closes_later);
}

fn connection_without_checkpoint(database: PathBuf) -> rusqlite::Result<rusqlite::Connection> {
    let connection = rusqlite::Connection::open_with_flags(
        database,
        OpenFlags::SQLITE_OPEN_READ_WRITE | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    connection.set_db_config(DbConfig::SQLITE_DBCONFIG_NO_CKPT_ON_CLOSE, true)?;
    connection.pragma_query(None, "user_version", |_| Ok(()))?;
    Ok(connection)
}

impl ConnectionOnOwnThread {
    async fn ask<T>(&mut self, request: impl FnOnce(Reply<T>) -> Request) -> Result<T> {
        let (reply, answer) = oneshot::channel();
        self.reply_expected = true;
        if let Some(requests) = &self.requests {
            drop(requests.send(request(reply)));
        }
        let answer = answer.await;
        self.reply_expected = false;
        answer.map_err(Error::connection_lost)?
    }
}

impl Drop for ConnectionOnOwnThread {
    fn drop(&mut self) {
        self.requests = None;
        if let Some(thread) = self.thread.take().filter(|_| !self.reply_expected) {
            drop(thread.join());
        }
    }
}

#[async_trait::async_trait]
impl Connection for ConnectionOnOwnThread {
    async fn exec(&mut self, schema: &Arc<Schema>, operation: Operation) -> Result<ExecResponse> {
        let schema = Arc::clone(schema);
        self.ask(|reply| Request::Execute(schema, Box::new(operation), reply))
            .await
    }

    fn is_valid(&self) -> bool {
        !self.reply_expected
            && self
                .requests
                .as_ref()
                .is_some_and(|requests| !requests.is_closed())
    }

    async fn push_schema(&mut self, schema: &Schema) -> Result<()> {
        let schema = Box::new(Schema {
            app: app::Schema::default(),
            db: schema.db.clone(),
            mapping: schema.mapping.clone(),
        });
        self.ask(|reply| Request::PushSchema(schema, reply)).await
    }

    async fn applied_migrations(&mut self) -> Result<Vec<AppliedMigration>> {
        self.ask(Request::AppliedMigrations).await
    }

    async fn apply_migration(&mut self, id: u64, name: &str, migration: &Migration) -> Result<()> {
        let name = name.to_owned();
        let Migration::Sql(sql) = migration;
        let migration = Migration::Sql(sql.clone());
        self.ask(|reply| Request::ApplyMigration(id, name, migration, reply))
            .await
    }
}
