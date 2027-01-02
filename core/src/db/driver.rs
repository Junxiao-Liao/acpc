use std::borrow::Cow;
use std::fs::File;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use toasty_core::Result;
use toasty_core::driver::{Capability, ConnectContext, Connection, Driver};
use toasty_driver_sqlite::{JournalMode, Sqlite, Synchronous};

use super::connection_thread::{WhenClosed, connect_on_own_thread};

const WAIT_FOR_OTHER_PROGRAMS: Duration = Duration::from_secs(5);
const WAIT_FOR_OTHER_PROGRAMS_IN_THE_LOG: Duration = Duration::from_millis(100);
const JOURNAL_SIZE_LIMIT_BYTES: &str = "8388608";
const WAL_AUTOCHECKPOINT_PAGES: &str = "1000";

const LOG_PAGE_BYTES: i64 = 4096;
pub(super) const LOG_PAGES: i64 = 32 * 1024 * 1024 / LOG_PAGE_BYTES;

#[derive(Debug)]
pub(super) struct SqliteOnOwnThreads {
    sqlite: Arc<Sqlite>,
    when_closed: WhenClosed,
    _older_versions_kept_out: Option<File>,
}

impl SqliteOnOwnThreads {
    pub(super) fn file(path: &Path, older_versions_kept_out: File) -> Self {
        let sqlite = sqlite_file(path).busy_timeout(WAIT_FOR_OTHER_PROGRAMS);
        Self::new(sqlite, Some(older_versions_kept_out))
    }

    pub(super) fn log_file(path: &Path) -> Self {
        let sqlite = sqlite_file(path)
            .pragma("page_size", LOG_PAGE_BYTES.to_string())
            .pragma("max_page_count", LOG_PAGES.to_string())
            .busy_timeout(WAIT_FOR_OTHER_PROGRAMS_IN_THE_LOG);
        Self {
            when_closed: WhenClosed::LeaveWrittenPagesBeside(path.to_path_buf()),
            ..Self::new(sqlite, None)
        }
    }

    pub(super) fn in_memory() -> Self {
        Self::new(
            Sqlite::in_memory().busy_timeout(WAIT_FOR_OTHER_PROGRAMS),
            None,
        )
    }

    fn new(sqlite: Sqlite, older_versions_kept_out: Option<File>) -> Self {
        let sqlite = sqlite.foreign_keys(true).synchronous(Synchronous::Normal);
        Self {
            sqlite: Arc::new(sqlite),
            when_closed: WhenClosed::MoveWrittenPagesIntoTheDatabase,
            _older_versions_kept_out: older_versions_kept_out,
        }
    }
}

fn sqlite_file(path: &Path) -> Sqlite {
    Sqlite::open(path)
        .journal_mode(JournalMode::Wal)
        .pragma("journal_size_limit", JOURNAL_SIZE_LIMIT_BYTES)
        .pragma("wal_autocheckpoint", WAL_AUTOCHECKPOINT_PAGES)
}

#[async_trait::async_trait]
impl Driver for SqliteOnOwnThreads {
    fn url(&self) -> Cow<'_, str> {
        self.sqlite.url()
    }

    fn capability(&self) -> &'static Capability {
        self.sqlite.capability()
    }

    async fn connect(&self, context: &ConnectContext) -> Result<Box<dyn Connection>> {
        let connection = connect_on_own_thread(
            Arc::clone(&self.sqlite),
            context.clone(),
            self.when_closed.clone(),
        )
        .await?;
        Ok(Box::new(connection))
    }

    fn max_connections(&self) -> Option<usize> {
        self.sqlite.max_connections()
    }

    async fn reset_db(&self) -> Result<()> {
        self.sqlite.reset_db().await
    }
}
