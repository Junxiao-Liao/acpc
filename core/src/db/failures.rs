use std::time::Duration;

const RETRIES_WHILE_IN_USE: u32 = 20;
const IN_USE: [&str; 2] = ["database is locked", "database table is locked"];
const DATABASE_FULL: &str = "database or disk is full";
const NOT_WRITABLE: [&str; 4] = [
    DATABASE_FULL,
    "disk I/O error",
    "attempt to write a readonly database",
    "unable to open database file",
];

#[derive(Default)]
pub(super) struct RetriesWhileInUse {
    made: u32,
}

impl RetriesWhileInUse {
    pub(super) fn delay_after<Output>(
        &mut self,
        result: &anyhow::Result<Output>,
    ) -> Option<Duration> {
        let error = result.as_ref().err()?;
        (self.made < RETRIES_WHILE_IN_USE && in_use(error)).then(|| {
            self.made += 1;
            retry_delay(self.made)
        })
    }
}

fn sqlite_message(error: &anyhow::Error) -> Option<&str> {
    error
        .chain()
        .find_map(|cause| match cause.downcast_ref::<rusqlite::Error>()? {
            rusqlite::Error::SqliteFailure(_, message) => message.as_deref(),
            _ => None,
        })
}

fn says_one_of(error: &anyhow::Error, causes: &[&str]) -> bool {
    sqlite_message(error)
        .is_some_and(|message| causes.iter().any(|cause| message.starts_with(cause)))
}

pub(super) fn database_is_full(error: &anyhow::Error) -> bool {
    says_one_of(error, &[DATABASE_FULL])
}

fn in_use(error: &anyhow::Error) -> bool {
    says_one_of(error, &IN_USE)
}

pub(crate) fn storage_error(error: &anyhow::Error) -> bool {
    in_use(error) || says_one_of(error, &NOT_WRITABLE)
}

pub(crate) fn storage_error_cause(error: &anyhow::Error) -> String {
    sqlite_message(error).map_or_else(|| error.root_cause().to_string(), str::to_owned)
}

pub(crate) fn retry_delay(attempt: u32) -> Duration {
    let jitter = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.subsec_nanos() % 17);
    Duration::from_millis(u64::from(attempt.min(8)) * 15 + u64::from(jitter))
}
