use std::time::Duration;

pub(crate) const BUSY_TIMEOUT_SQL: &str = "PRAGMA busy_timeout = 5000";
pub(crate) const JOURNAL_MODE_WAL_SQL: &str = "PRAGMA journal_mode = WAL";
pub(crate) const JOURNAL_SIZE_LIMIT_SQL: &str = "PRAGMA journal_size_limit = 8388608";
pub(crate) const WAL_AUTOCHECKPOINT_SQL: &str = "PRAGMA wal_autocheckpoint = 1000";
pub(crate) const SYNCHRONOUS_NORMAL_SQL: &str = "PRAGMA synchronous = NORMAL";
pub(crate) const FOREIGN_KEYS_ON_SQL: &str = "PRAGMA foreign_keys = ON";

const RETRIES_WHILE_IN_USE: u32 = 20;

pub(crate) fn unsupported_multiprocess_wal(error: impl std::fmt::Display) -> bool {
    error
        .to_string()
        .contains("experimental multiprocess WAL is not supported")
}

pub fn database_shared_by_programs(path_text: &str) -> turso::Builder {
    let builder = turso::Builder::new_local(path_text).experimental_multiprocess_wal(true);
    if cfg!(windows) {
        builder.with_io(turso::IoBackend::IOCP)
    } else {
        builder
    }
}

pub(crate) async fn open_local_database(path_text: &str) -> anyhow::Result<turso::Database> {
    match database_shared_by_programs(path_text).build().await {
        Ok(database) => Ok(database),
        Err(error) if unsupported_multiprocess_wal(&error) => {
            Ok(turso::Builder::new_local(path_text).build().await?)
        }
        Err(error) => Err(error.into()),
    }
}

pub(crate) async fn configure_file_connection(
    connection: &turso::Connection,
) -> anyhow::Result<()> {
    connection.busy_timeout(Duration::from_secs(5))?;
    for statement in [
        JOURNAL_MODE_WAL_SQL,
        JOURNAL_SIZE_LIMIT_SQL,
        WAL_AUTOCHECKPOINT_SQL,
        SYNCHRONOUS_NORMAL_SQL,
        FOREIGN_KEYS_ON_SQL,
    ] {
        apply_pragma(connection, statement).await?;
    }
    Ok(())
}

async fn apply_pragma(connection: &turso::Connection, statement: &str) -> anyhow::Result<()> {
    let mut rows = connection.query(statement, ()).await?;
    while rows.next().await?.is_some() {}
    Ok(())
}

#[derive(Default)]
pub struct RetriesWhileInUse {
    made: u32,
}

impl RetriesWhileInUse {
    pub fn delay_after<Output>(&mut self, result: &anyhow::Result<Output>) -> Option<Duration> {
        let error = result.as_ref().err()?;
        let in_use = transient_sqlite_error(error) || log_was_just_shortened(error);
        (in_use && self.made < RETRIES_WHILE_IN_USE).then(|| {
            self.made += 1;
            retry_delay(self.made)
        })
    }
}

fn log_was_just_shortened(error: &anyhow::Error) -> bool {
    cfg!(windows) && format!("{error:#}").contains("unexpected end of file")
}

fn transient_sqlite_error(error: &anyhow::Error) -> bool {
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

pub(crate) fn storage_error(error: &anyhow::Error) -> bool {
    let message = format!("{error:#}").to_ascii_lowercase();
    transient_sqlite_error(error)
        || [
            "disk is full",
            "i/o error",
            "readonly",
            "read-only",
            "unable to open",
        ]
        .iter()
        .any(|part| message.contains(part))
}

pub(crate) fn storage_error_cause(error: &anyhow::Error) -> String {
    let cause = error.root_cause();
    match cause.downcast_ref::<turso::Error>() {
        Some(turso::Error::IoError(kind, _)) => kind.to_string(),
        _ => cause.to_string(),
    }
}

pub(crate) fn retry_delay(attempt: u32) -> Duration {
    let jitter = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.subsec_nanos() % 17);
    Duration::from_millis(u64::from(attempt.min(8)) * 15 + u64::from(jitter))
}
