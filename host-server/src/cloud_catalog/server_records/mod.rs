mod copy;
pub(crate) mod harnesses;
pub(crate) mod log_entries;
mod people;
mod services;
pub(crate) mod sign_ins;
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
