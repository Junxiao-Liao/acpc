use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, PoisonError, RwLock};

use super::state::SessionRecord;

#[derive(Clone)]
pub(crate) struct People {
    admin: Option<Arc<str>>,
    added: Arc<RwLock<BTreeMap<String, u64>>>,
}

impl People {
    pub(super) fn from_settings(allowlist: BTreeSet<String>) -> Self {
        Self {
            admin: None,
            added: Arc::new(RwLock::new(
                allowlist.into_iter().map(|email| (email, 0)).collect(),
            )),
        }
    }

    pub(super) fn managed_by(admin: &str, added: BTreeMap<String, u64>) -> Self {
        Self {
            admin: Some(Arc::from(admin)),
            added: Arc::new(RwLock::new(added)),
        }
    }

    pub(crate) fn admin(&self) -> Option<&str> {
        self.admin.as_deref()
    }

    pub(crate) fn is_admin(&self, email: &str) -> bool {
        self.admin() == Some(email)
    }

    pub(crate) fn may_sign_in(&self, email: &str) -> bool {
        self.is_admin(email) || self.added_at(email).is_some()
    }

    pub(super) fn accept(&self, sign_in: &SessionRecord) -> bool {
        self.is_admin(&sign_in.subject)
            || self
                .added_at(&sign_in.subject)
                .is_some_and(|added_at| added_at <= sign_in.issued_at)
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn add(&self, email: String, now: u64) {
        self.added
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .entry(email)
            .or_insert(now);
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn remove(&self, email: &str) {
        self.added
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(email);
    }

    #[cfg(feature = "cloud-catalog")]
    pub(crate) fn everybody_else(&self) -> Vec<String> {
        self.added
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .keys()
            .filter(|email| !self.is_admin(email))
            .cloned()
            .collect()
    }

    fn added_at(&self, email: &str) -> Option<u64> {
        self.added
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(email)
            .copied()
    }
}
