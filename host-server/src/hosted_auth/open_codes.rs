use std::collections::HashMap;
use std::time::Duration;

use tokio::time::Instant;

pub(super) const CODE_LIFETIME: Duration = Duration::from_secs(15 * 60);
const WRONG_TRIES_PER_CODE: u8 = 5;

struct Code {
    digest: [u8; 32],
    expires_at: Instant,
    wrong_tries: u8,
}

#[derive(Default)]
pub(super) struct OpenCodes {
    by_address: HashMap<String, Vec<Code>>,
}

impl OpenCodes {
    pub(super) fn add(&mut self, address: String, digest: [u8; 32], now: Instant) {
        self.forget_expired(now);
        self.by_address.entry(address).or_default().push(Code {
            digest,
            expires_at: now + CODE_LIFETIME,
            wrong_tries: 0,
        });
    }

    pub(super) fn redeem(
        &mut self,
        address: &str,
        now: Instant,
        matches: impl Fn(&[u8; 32]) -> bool,
    ) -> bool {
        self.forget_expired(now);
        let Some(codes) = self.by_address.get_mut(address) else {
            return false;
        };
        let used = codes
            .iter()
            .position(|code| code.wrong_tries < WRONG_TRIES_PER_CODE && matches(&code.digest));
        match used {
            Some(used) => drop(codes.drain(..=used)),
            None => codes
                .iter_mut()
                .for_each(|code| code.wrong_tries = code.wrong_tries.saturating_add(1)),
        }
        used.is_some()
    }

    #[cfg(feature = "cloud-catalog")]
    pub(super) fn forget(&mut self, address: &str) {
        self.by_address.remove(address);
    }

    fn forget_expired(&mut self, now: Instant) {
        self.by_address.retain(|_, codes| {
            codes.retain(|code| code.expires_at > now);
            !codes.is_empty()
        });
    }
}
