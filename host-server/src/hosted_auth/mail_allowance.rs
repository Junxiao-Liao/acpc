use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

pub(super) const TIME_BETWEEN_MAILS: Duration = Duration::from_secs(60);
const MAILS_PER_WINDOW: usize = 3;
const WINDOW: Duration = Duration::from_secs(15 * 60);
const REMEMBERED_ADDRESSES: usize = 65_536;

#[derive(Default)]
struct Mails {
    sent: Vec<Instant>,
    pause_ends: Option<Instant>,
}

#[derive(Default)]
pub(super) struct MailAllowance {
    by_address: HashMap<String, Mails>,
}

pub(super) struct MailDecision {
    pub granted: bool,
    pub next_in: Duration,
}

impl MailAllowance {
    pub(super) fn take(&mut self, address: &str, now: Instant) -> MailDecision {
        self.forget_old(now);
        if !self.by_address.contains_key(address) && self.by_address.len() >= REMEMBERED_ADDRESSES {
            self.forget_longest_unused();
        }
        let mails = self.by_address.entry(address.to_owned()).or_default();
        let granted = mails.next_in(now).is_zero();
        if granted {
            mails.sent.push(now);
            mails.pause_ends = Some(now + TIME_BETWEEN_MAILS);
        }
        MailDecision {
            granted,
            next_in: mails.next_in(now),
        }
    }

    pub(super) fn give_back(&mut self, address: &str, taken_at: Instant) {
        if let Some(mails) = self.by_address.get_mut(address) {
            mails.sent.retain(|sent| *sent != taken_at);
        }
    }

    pub(super) fn end_pause(&mut self, address: &str) {
        if let Some(mails) = self.by_address.get_mut(address) {
            mails.pause_ends = None;
        }
    }

    fn forget_old(&mut self, now: Instant) {
        self.by_address.retain(|_, mails| {
            mails
                .sent
                .retain(|sent| now.saturating_duration_since(*sent) < WINDOW);
            !mails.sent.is_empty() || !mails.next_in(now).is_zero()
        });
    }

    fn forget_longest_unused(&mut self) {
        let longest_unused = self
            .by_address
            .iter()
            .min_by_key(|(_, mails)| mails.sent.last().copied())
            .map(|(address, _)| address.clone());
        if let Some(address) = longest_unused {
            self.by_address.remove(&address);
        }
    }
}

impl Mails {
    fn next_in(&self, now: Instant) -> Duration {
        let pause = self
            .pause_ends
            .map_or(Duration::ZERO, |ends| ends.saturating_duration_since(now));
        let allowance = self
            .sent
            .iter()
            .rev()
            .nth(MAILS_PER_WINDOW - 1)
            .map_or(Duration::ZERO, |sent| {
                (*sent + WINDOW).saturating_duration_since(now)
            });
        pause.max(allowance)
    }
}
