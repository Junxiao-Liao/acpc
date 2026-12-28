use std::collections::BTreeMap;
use std::sync::{Arc, PoisonError, RwLock};

use sha2::{Digest, Sha256};

use super::state::SessionRecord;

#[derive(Clone)]
pub(crate) struct Account {
    pub password_hash: String,
    pub added_at: u64,
}

impl Account {
    pub(super) fn password_mark(&self) -> String {
        hex::encode(Sha256::digest(self.password_hash.as_bytes()))
    }
}

#[derive(Clone)]
pub(crate) struct People {
    admin: Arc<str>,
    accounts: Arc<RwLock<BTreeMap<String, Account>>>,
}

impl People {
    pub(super) fn new(admin: &str, accounts: BTreeMap<String, Account>) -> Self {
        Self {
            admin: Arc::from(admin),
            accounts: Arc::new(RwLock::new(accounts)),
        }
    }

    pub(crate) fn is_admin(&self, name: &str) -> bool {
        self.admin.as_ref() == name
    }

    pub(super) fn accept(&self, sign_in: &SessionRecord) -> bool {
        self.account(&sign_in.subject)
            .is_some_and(|account| account.password_mark() == sign_in.password)
    }

    pub(crate) fn account(&self, name: &str) -> Option<Account> {
        self.accounts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }

    pub(crate) fn keep(&self, name: String, account: Account) {
        self.accounts
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name, account);
    }

    pub(crate) fn remove(&self, name: &str) {
        self.accounts
            .write()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name);
    }

    pub(crate) fn everybody(&self) -> Vec<(String, u64)> {
        let mut everybody: Vec<_> = self
            .accounts
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .iter()
            .map(|(name, account)| (name.clone(), account.added_at))
            .collect();
        everybody.sort_by_key(|(name, _)| !self.is_admin(name));
        everybody
    }
}
