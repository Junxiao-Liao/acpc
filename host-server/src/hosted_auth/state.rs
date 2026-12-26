use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::net::IpAddr;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use super::attempts::{AttemptLimit, network_of};
use super::mail_allowance::{MailAllowance, MailDecision};
use super::open_codes::OpenCodes;

pub(crate) struct SessionRecord {
    pub subject: String,
    pub jti: Uuid,
    pub expires_at: u64,
}

struct ActiveSession {
    record: SessionRecord,
    lifetime: watch::Sender<()>,
}

pub(crate) struct AuthState {
    open_codes: OpenCodes,
    sessions: HashMap<Uuid, ActiveSession>,
    requests_by_network: AttemptLimit<IpAddr>,
    mails: MailAllowance,
    verifications_by_network: AttemptLimit<IpAddr>,
}

impl Default for AuthState {
    fn default() -> Self {
        let minute = Duration::from_secs(60);
        Self {
            open_codes: OpenCodes::default(),
            sessions: HashMap::new(),
            requests_by_network: AttemptLimit::new(10, minute),
            mails: MailAllowance::default(),
            verifications_by_network: AttemptLimit::new(30, minute),
        }
    }
}

impl AuthState {
    pub(super) fn admit_code_request(
        &mut self,
        visitor: Option<IpAddr>,
        now: Instant,
    ) -> Result<(), Duration> {
        visitor.map_or(Ok(()), |address| {
            self.requests_by_network.admit(network_of(address), now)
        })
    }

    pub(super) fn take_mail(&mut self, email: &str, now: Instant) -> MailDecision {
        self.mails.take(email, now)
    }

    pub(super) fn give_mail_back(&mut self, email: &str, handed_over_at: Instant) {
        self.mails.give_back(email, handed_over_at);
    }

    pub(super) fn admit_verification(
        &mut self,
        visitor: Option<IpAddr>,
        now: Instant,
    ) -> Result<(), Duration> {
        visitor.map_or(Ok(()), |address| {
            self.verifications_by_network
                .admit(network_of(address), now)
        })
    }

    pub(super) fn add_code(&mut self, email: String, digest: [u8; 32], now: Instant) {
        self.open_codes.add(email, digest, now);
    }

    pub(super) fn redeem_code(
        &mut self,
        email: &str,
        now: Instant,
        matches: impl Fn(&[u8; 32]) -> bool,
    ) -> bool {
        let redeemed = self.open_codes.redeem(email, now, matches);
        if redeemed {
            self.mails.end_pause(email);
        }
        redeemed
    }

    pub(crate) fn insert_session(&mut self, record: SessionRecord, now: u64) -> bool {
        self.cleanup_sessions(now);
        match self.sessions.entry(record.jti) {
            Entry::Vacant(entry) => {
                entry.insert(ActiveSession {
                    record,
                    lifetime: watch::Sender::new(()),
                });
                true
            }
            Entry::Occupied(_) => false,
        }
    }

    pub(crate) fn validate_session(&mut self, record: &SessionRecord, now: u64) -> bool {
        self.cleanup_sessions(now);
        self.active_session(record).is_some()
    }

    pub(crate) fn watch_session(&self, record: &SessionRecord) -> Option<watch::Receiver<()>> {
        self.active_session(record)
            .map(|active| active.lifetime.subscribe())
    }

    fn active_session(&self, record: &SessionRecord) -> Option<&ActiveSession> {
        self.sessions.get(&record.jti).filter(|active| {
            active.record.subject == record.subject && active.record.expires_at == record.expires_at
        })
    }

    pub(crate) fn revoke_session(&mut self, jti: Uuid) {
        self.sessions.remove(&jti);
    }

    fn cleanup_sessions(&mut self, now: u64) {
        self.sessions
            .retain(|_, session| session.record.expires_at > now);
    }
}
