use std::net::IpAddr;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use super::attempts::{AttemptLimit, network_of};
use super::sign_ins::{LeftSignIns, SignIns};

const TRIES_OF_A_NETWORK: u32 = 20;
const TRIES_FOR_A_NAME: u32 = 20;
const MINUTE: Duration = Duration::from_secs(60);

pub(crate) struct SessionRecord {
    pub subject: String,
    pub jti: Uuid,
    pub password: String,
    pub expires_at: u64,
}

pub(crate) struct AuthState {
    sign_ins: SignIns,
    tries_by_network: AttemptLimit<IpAddr>,
    tries_by_name: AttemptLimit<String>,
}

impl AuthState {
    pub(super) fn new(sign_ins: SignIns) -> Self {
        Self {
            sign_ins,
            tries_by_network: AttemptLimit::new(TRIES_OF_A_NETWORK, MINUTE),
            tries_by_name: AttemptLimit::new(TRIES_FOR_A_NAME, 10 * MINUTE),
        }
    }

    pub(super) fn admit_network(
        &mut self,
        visitor: Option<IpAddr>,
        now: Instant,
    ) -> Result<(), Duration> {
        visitor.map_or(Ok(()), |address| {
            self.tries_by_network.admit(network_of(address), now)
        })
    }

    pub(super) fn admit_name(&mut self, name: &str, now: Instant) -> Result<(), Duration> {
        self.tries_by_name.admit(name.to_owned(), now)
    }

    pub(super) fn forget_tries_for(&mut self, name: &str) {
        self.tries_by_name.forget(name);
    }

    pub(crate) fn is_open(&self, record: &SessionRecord) -> bool {
        self.sign_ins
            .is_open(record, jsonwebtoken::get_current_timestamp())
    }

    pub(super) fn recognise(&mut self, record: &SessionRecord) -> bool {
        self.sign_ins
            .recognise(record, jsonwebtoken::get_current_timestamp())
    }

    pub(crate) fn watch_session(&mut self, record: &SessionRecord) -> Option<watch::Receiver<()>> {
        self.sign_ins
            .watch(record, jsonwebtoken::get_current_timestamp())
    }

    pub(super) fn end_all_of(&mut self, name: &str) {
        self.tries_by_name.forget(name);
        self.sign_ins.end_all_of(name);
    }

    pub(super) fn end_session(&mut self, record: &SessionRecord) -> LeftSignIns {
        self.sign_ins
            .end(record, jsonwebtoken::get_current_timestamp())
    }
}
