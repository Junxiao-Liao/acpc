use std::net::IpAddr;
use std::time::Duration;

use tokio::sync::watch;
use tokio::time::Instant;
use uuid::Uuid;

use super::attempts::{AttemptLimit, network_of};
use super::mail_allowance::{MailAllowance, MailDecision};
use super::open_codes::OpenCodes;
use super::sign_ins::{LeftSignIns, SignIns};

pub(crate) struct SessionRecord {
    pub subject: String,
    pub jti: Uuid,
    pub issued_at: u64,
    pub expires_at: u64,
}

pub(crate) struct AuthState {
    open_codes: OpenCodes,
    sign_ins: SignIns,
    requests_by_network: AttemptLimit<IpAddr>,
    mails: MailAllowance,
    verifications_by_network: AttemptLimit<IpAddr>,
}

impl AuthState {
    pub(super) fn new(sign_ins: SignIns) -> Self {
        let minute = Duration::from_secs(60);
        Self {
            open_codes: OpenCodes::default(),
            sign_ins,
            requests_by_network: AttemptLimit::new(10, minute),
            mails: MailAllowance::default(),
            verifications_by_network: AttemptLimit::new(30, minute),
        }
    }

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

    #[cfg(feature = "cloud-catalog")]
    pub(super) fn end_all_of(&mut self, email: &str) {
        self.open_codes.forget(email);
        self.sign_ins.end_all_of(email);
    }

    pub(super) fn end_session(&mut self, record: &SessionRecord) -> LeftSignIns {
        self.sign_ins
            .end(record, jsonwebtoken::get_current_timestamp())
    }
}
