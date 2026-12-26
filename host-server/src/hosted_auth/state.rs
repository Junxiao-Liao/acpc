use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::net::IpAddr;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use super::attempts::{AttemptLimit, network_of};

const CODE_LIFETIME: Duration = Duration::from_secs(5 * 60);
const TIME_BETWEEN_CODES: Duration = Duration::from_secs(60);

pub(crate) struct SessionRecord {
    pub subject: String,
    pub jti: Uuid,
    pub expires_at: u64,
}

pub(crate) struct Challenge {
    pub digest: [u8; 32],
    pub expires_at: Instant,
    pub attempts: u8,
}

struct ActiveSession {
    record: SessionRecord,
    lifetime: watch::Sender<()>,
}

pub(crate) struct AuthState {
    challenges: HashMap<String, Challenge>,
    sessions: HashMap<Uuid, ActiveSession>,
    requests_by_network: AttemptLimit<IpAddr>,
    requests_by_email: AttemptLimit<String>,
    verifications_by_network: AttemptLimit<IpAddr>,
    last_codes: HashMap<String, Instant>,
}

impl Default for AuthState {
    fn default() -> Self {
        let minute = Duration::from_secs(60);
        Self {
            challenges: HashMap::new(),
            sessions: HashMap::new(),
            requests_by_network: AttemptLimit::new(10, minute),
            requests_by_email: AttemptLimit::new(3, 15 * minute),
            verifications_by_network: AttemptLimit::new(30, minute),
            last_codes: HashMap::new(),
        }
    }
}

pub(crate) enum ChallengeInspection {
    Missing,
    Blocked,
    Open { digest: [u8; 32] },
}

impl AuthState {
    pub(crate) fn allow_code_request_from(&mut self, address: IpAddr, now: Instant) -> bool {
        self.requests_by_network.allow(network_of(address), now)
    }

    pub(crate) fn allow_code_request_for(&mut self, email: &str, now: Instant) -> bool {
        self.last_codes
            .retain(|_, sent| now.saturating_duration_since(*sent) < TIME_BETWEEN_CODES);
        self.requests_by_email.allow(email.to_owned(), now) && !self.last_codes.contains_key(email)
    }

    pub(crate) fn allow_verification_from(&mut self, address: IpAddr, now: Instant) -> bool {
        self.verifications_by_network
            .allow(network_of(address), now)
    }

    pub(crate) fn cleanup_challenges(&mut self, now: Instant) {
        self.challenges
            .retain(|_, challenge| challenge.expires_at > now);
    }

    pub(crate) fn insert_challenge(&mut self, email: String, digest: [u8; 32], now: Instant) {
        self.last_codes.insert(email.clone(), now);
        self.challenges.insert(
            email,
            Challenge {
                digest,
                expires_at: now + CODE_LIFETIME,
                attempts: 0,
            },
        );
    }

    pub(crate) fn inspect_challenge(&mut self, email: &str, now: Instant) -> ChallengeInspection {
        self.cleanup_challenges(now);
        let Some(challenge) = self.challenges.get_mut(email) else {
            return ChallengeInspection::Missing;
        };
        if challenge.attempts >= 5 {
            return ChallengeInspection::Blocked;
        }
        challenge.attempts += 1;
        ChallengeInspection::Open {
            digest: challenge.digest,
        }
    }

    pub(crate) fn complete_challenge(&mut self, email: &str) {
        self.challenges.remove(email);
        self.last_codes.remove(email);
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
