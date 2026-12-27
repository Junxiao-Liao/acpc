#[cfg(target_os = "linux")]
mod copy;
#[cfg(target_os = "linux")]
pub(crate) mod harnesses;
mod people;
#[cfg(target_os = "linux")]
pub(crate) mod sign_ins;
#[cfg(target_os = "linux")]
mod space;

#[derive(Clone)]
pub(crate) struct ServerRecords {
    db: toasty::Db,
}

impl ServerRecords {
    pub(super) fn new(db: toasty::Db) -> Self {
        Self { db }
    }

    fn db(&self) -> toasty::Db {
        self.db.clone()
    }
}
