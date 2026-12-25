use std::collections::HashMap;
use std::collections::hash_map::Entry;
use std::hash::Hash;
use std::net::IpAddr;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

const ENTRY_CAP: usize = 4096;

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

struct EmailIssue {
    started: Instant,
    count: u32,
    last_issued: Option<Instant>,
}

#[derive(Clone, Copy)]
struct RateEntry {
    started: Instant,
    count: u32,
}

#[derive(Default)]
pub(crate) struct AuthState {
    challenges: HashMap<String, Challenge>,
    sessions: HashMap<Uuid, ActiveSession>,
    issue_ips: HashMap<IpAddr, RateEntry>,
    issue_emails: HashMap<String, EmailIssue>,
    verify_ips: HashMap<IpAddr, RateEntry>,
}

pub(crate) enum ChallengeInspection {
    Missing,
    Blocked,
    Open { digest: [u8; 32] },
}

impl AuthState {
    pub(crate) fn record_issue_ip(&mut self, ip: IpAddr, now: Instant) -> bool {
        record_rate(&mut self.issue_ips, ip, 10, Duration::from_secs(60), now)
    }

    pub(crate) fn record_verify_ip(&mut self, ip: IpAddr, now: Instant) -> bool {
        record_rate(&mut self.verify_ips, ip, 30, Duration::from_secs(60), now)
    }

    pub(crate) fn record_issue_email(&mut self, email: &str, now: Instant) -> bool {
        let window = Duration::from_secs(15 * 60);
        self.issue_emails
            .retain(|_, entry| !expired(now, entry.started, window));
        if let Some(entry) = self.issue_emails.get_mut(email) {
            if expired(now, entry.started, window) {
                entry.started = now;
                entry.count = 0;
            }
            if entry.count >= 3 {
                return false;
            }
            entry.count += 1;
            return true;
        }
        if self.issue_emails.len() >= ENTRY_CAP {
            let oldest = self
                .issue_emails
                .iter()
                .min_by_key(|(_, entry)| entry.started)
                .map(|(key, _)| key.clone());
            let Some(oldest) = oldest else {
                return false;
            };
            self.issue_emails.remove(&oldest);
        }
        self.issue_emails.insert(
            email.to_owned(),
            EmailIssue {
                started: now,
                count: 1,
                last_issued: None,
            },
        );
        true
    }

    pub(crate) fn reissue_ready(&self, email: &str, now: Instant) -> bool {
        self.issue_emails
            .get(email)
            .and_then(|entry| entry.last_issued)
            .is_none_or(|issued| {
                now.checked_duration_since(issued)
                    .is_none_or(|elapsed| elapsed >= Duration::from_secs(60))
            })
    }

    pub(crate) fn mark_issued(&mut self, email: &str, now: Instant) {
        if let Some(entry) = self.issue_emails.get_mut(email) {
            entry.last_issued = Some(now);
        }
    }

    pub(crate) fn cleanup_challenges(&mut self, now: Instant) {
        self.challenges
            .retain(|_, challenge| challenge.expires_at > now);
    }

    pub(crate) fn challenge_capacity_available(&self) -> bool {
        self.challenges.len() < ENTRY_CAP
    }

    pub(crate) fn insert_challenge(&mut self, email: String, digest: [u8; 32], now: Instant) {
        self.challenges.insert(
            email,
            Challenge {
                digest,
                expires_at: now + Duration::from_secs(5 * 60),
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

    pub(crate) fn consume_challenge(&mut self, email: &str) -> bool {
        self.challenges.remove(email).is_some()
    }

    pub(crate) fn insert_session(&mut self, record: SessionRecord, now: u64) -> bool {
        self.cleanup_sessions(now);
        if self.sessions.len() >= ENTRY_CAP {
            return false;
        }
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

fn record_rate<K>(
    entries: &mut HashMap<K, RateEntry>,
    key: K,
    limit: u32,
    window: Duration,
    now: Instant,
) -> bool
where
    K: Eq + Hash,
{
    entries.retain(|_, entry| !expired(now, entry.started, window));
    if let Some(entry) = entries.get_mut(&key) {
        if entry.count >= limit {
            return false;
        }
        entry.count += 1;
        return true;
    }
    if entries.len() >= ENTRY_CAP {
        return false;
    }
    entries.insert(
        key,
        RateEntry {
            started: now,
            count: 1,
        },
    );
    true
}

fn expired(now: Instant, started: Instant, window: Duration) -> bool {
    now.checked_duration_since(started)
        .is_none_or(|elapsed| elapsed >= window)
}
