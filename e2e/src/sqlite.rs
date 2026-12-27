use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use rusqlite::types::{FromSql, ToSqlOutput, Value};
use rusqlite::{Params, ToSql, params_from_iter};
use tokio::task::spawn_blocking;

const WAIT_FOR_OTHER_PROGRAMS: Duration = Duration::from_secs(5);

#[derive(Clone)]
pub struct Connection {
    connection: Arc<Mutex<rusqlite::Connection>>,
}

pub trait StatementValues {
    fn owned(self) -> rusqlite::Result<Vec<Value>>;
}

impl StatementValues for () {
    fn owned(self) -> rusqlite::Result<Vec<Value>> {
        Ok(Vec::new())
    }
}

impl<Item: ToSql, const COUNT: usize> StatementValues for [Item; COUNT] {
    fn owned(self) -> rusqlite::Result<Vec<Value>> {
        self.iter().map(owned_value).collect()
    }
}

impl<First: ToSql, Second: ToSql> StatementValues for (First, Second) {
    fn owned(self) -> rusqlite::Result<Vec<Value>> {
        Ok(vec![owned_value(&self.0)?, owned_value(&self.1)?])
    }
}

impl<First: ToSql, Second: ToSql, Third: ToSql> StatementValues for (First, Second, Third) {
    fn owned(self) -> rusqlite::Result<Vec<Value>> {
        Ok(vec![
            owned_value(&self.0)?,
            owned_value(&self.1)?,
            owned_value(&self.2)?,
        ])
    }
}

impl StatementValues for Vec<Value> {
    fn owned(self) -> rusqlite::Result<Vec<Value>> {
        Ok(self)
    }
}

fn owned_value(value: &impl ToSql) -> rusqlite::Result<Value> {
    Ok(match value.to_sql()? {
        ToSqlOutput::Owned(value) => value,
        ToSqlOutput::Borrowed(value) => value.try_into()?,
        _ => Value::Null,
    })
}

impl Connection {
    pub async fn open(database: &Path) -> anyhow::Result<Self> {
        let database = database.to_path_buf();
        let connection = spawn_blocking(move || -> rusqlite::Result<_> {
            let connection = rusqlite::Connection::open(database)?;
            connection.busy_timeout(WAIT_FOR_OTHER_PROGRAMS)?;
            Ok(connection)
        })
        .await??;
        Ok(Self {
            connection: Arc::new(Mutex::new(connection)),
        })
    }

    async fn run<Output: Send + 'static>(
        &self,
        action: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<Output> + Send + 'static,
    ) -> anyhow::Result<Output> {
        let connection = Arc::clone(&self.connection);
        let output = spawn_blocking(move || {
            action(&connection.lock().unwrap_or_else(PoisonError::into_inner))
        })
        .await??;
        Ok(output)
    }

    pub async fn execute(
        &self,
        statement: impl Into<String>,
        values: impl StatementValues,
    ) -> anyhow::Result<usize> {
        let (statement, values) = (statement.into(), values.owned()?);
        self.run(move |connection| connection.execute(&statement, params_from_iter(values)))
            .await
    }

    pub async fn execute_batch(&self, statements: impl Into<String>) -> anyhow::Result<()> {
        let statements = statements.into();
        self.run(move |connection| connection.execute_batch(&statements))
            .await
    }

    pub async fn query(
        &self,
        statement: impl Into<String>,
        values: impl StatementValues,
    ) -> anyhow::Result<Rows> {
        let (statement, values) = (statement.into(), values.owned()?);
        let rows = self
            .run(move |connection| stored_rows(connection, &statement, params_from_iter(values)))
            .await?;
        Ok(Rows {
            rows: rows.into_iter(),
        })
    }
}

fn stored_rows(
    connection: &rusqlite::Connection,
    statement: &str,
    values: impl Params,
) -> rusqlite::Result<Vec<Row>> {
    let mut statement = connection.prepare(statement)?;
    let columns = statement.column_count();
    statement
        .query_map(values, |row| {
            (0..columns)
                .map(|column| row.get(column))
                .collect::<rusqlite::Result<_>>()
                .map(|values| Row { values })
        })?
        .collect()
}

pub struct Rows {
    rows: std::vec::IntoIter<Row>,
}

impl Iterator for Rows {
    type Item = Row;

    fn next(&mut self) -> Option<Row> {
        self.rows.next()
    }
}

pub struct Row {
    values: Vec<Value>,
}

impl Row {
    pub fn get<Output: FromSql>(&self, column: usize) -> anyhow::Result<Output> {
        let value = self
            .values
            .get(column)
            .ok_or_else(|| anyhow::anyhow!("the row has no column {column}"))?;
        Ok(Output::column_result(value.into())?)
    }
}
