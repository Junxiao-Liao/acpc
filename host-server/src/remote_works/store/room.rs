use std::cmp::Reverse;
use std::collections::BTreeMap;

use uuid::Uuid;

use super::{Bridged, WorkEntry};

const OWNER_BYTES: usize = 256 * 1024 * 1024;

impl Bridged {
    fn bytes(&self) -> usize {
        self.history.bytes() + self.controls_bytes
    }
}

pub(super) fn make_room(works: &mut BTreeMap<Uuid, WorkEntry>, owner: &str) {
    let used: usize = works
        .values()
        .filter(|entry| entry.owner == owner)
        .filter_map(|entry| entry.backend.bridged())
        .map(Bridged::bytes)
        .sum();
    let mut excess = used.saturating_sub(OWNER_BYTES);
    if excess == 0 {
        return;
    }
    let mut oldest_first: Vec<(bool, i64, Uuid)> = works
        .iter()
        .filter(|(_, entry)| entry.owner == owner && entry.backend.bridged().is_some())
        .map(|(id, entry)| (entry.summary.active, entry.summary.last_activity_ms, *id))
        .collect();
    oldest_first.sort_unstable();
    let (connected, disconnected): (Vec<_>, Vec<_>) =
        oldest_first.into_iter().partition(|(active, ..)| *active);
    for (_, _, id) in &disconnected {
        excess = excess.saturating_sub(release(works, id, excess));
    }
    for (_, _, id) in &disconnected {
        if excess == 0 {
            return;
        }
        if let Some(removed) = works.remove(id) {
            removed.closed.send_replace(true);
            excess = excess.saturating_sub(removed.backend.bridged().map_or(0, Bridged::bytes));
        }
    }
    let mut largest_first = connected;
    largest_first.sort_unstable_by_key(|(_, _, id)| {
        Reverse(
            works
                .get(id)
                .and_then(|entry| entry.backend.bridged())
                .map_or(0, Bridged::bytes),
        )
    });
    for (_, _, id) in &largest_first {
        excess = excess.saturating_sub(release(works, id, excess));
    }
}

fn release(works: &mut BTreeMap<Uuid, WorkEntry>, id: &Uuid, wanted: usize) -> usize {
    works
        .get_mut(id)
        .and_then(|entry| entry.backend.bridged_mut())
        .map_or(0, |bridged| bridged.history.release(wanted))
}
