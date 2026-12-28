use std::borrow::Borrow;
use std::collections::HashMap;
use std::hash::Hash;
use std::net::{IpAddr, Ipv6Addr};
use std::time::Duration;

use tokio::time::Instant;

const REMEMBERED_KEYS: usize = 1024;

struct Attempts {
    started: Instant,
    count: u32,
}

pub(super) struct AttemptLimit<K> {
    most: u32,
    window: Duration,
    by_key: HashMap<K, Attempts>,
}

impl<K: Clone + Eq + Hash> AttemptLimit<K> {
    pub(super) fn new(most: u32, window: Duration) -> Self {
        Self {
            most,
            window,
            by_key: HashMap::new(),
        }
    }

    pub(super) fn admit(&mut self, key: K, now: Instant) -> Result<(), Duration> {
        self.by_key
            .retain(|_, attempts| now.saturating_duration_since(attempts.started) < self.window);
        if !self.by_key.contains_key(&key) && self.by_key.len() >= REMEMBERED_KEYS {
            self.forget_least_active();
        }
        let attempts = self.by_key.entry(key).or_insert(Attempts {
            started: now,
            count: 0,
        });
        if attempts.count >= self.most {
            return Err((attempts.started + self.window).saturating_duration_since(now));
        }
        attempts.count += 1;
        Ok(())
    }

    pub(super) fn forget<Q: Eq + Hash + ?Sized>(&mut self, key: &Q)
    where
        K: Borrow<Q>,
    {
        self.by_key.remove(key);
    }

    fn forget_least_active(&mut self) {
        let least_active = self
            .by_key
            .iter()
            .min_by_key(|(_, attempts)| (attempts.count, attempts.started))
            .map(|(key, _)| key.clone());
        if let Some(key) = least_active {
            self.by_key.remove(&key);
        }
    }
}

pub(super) fn network_of(address: IpAddr) -> IpAddr {
    match address.to_canonical() {
        IpAddr::V6(address) => {
            let [a, b, c, d, ..] = address.segments();
            Ipv6Addr::new(a, b, c, d, 0, 0, 0, 0).into()
        }
        address @ IpAddr::V4(_) => address,
    }
}
