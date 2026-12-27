use std::path::Path;

use super::BYTES_PER_MB;

const KEPT_FREE: u64 = 512 * BYTES_PER_MB;

#[derive(Clone, Copy, Default)]
pub(crate) struct Disk {
    pub total: u64,
    pub free: u64,
}

impl Disk {
    pub(crate) fn of(folder: &Path) -> Self {
        rustix::fs::statvfs(folder).map_or_else(
            |_| Self::default(),
            |disk| Self {
                total: disk.f_blocks.saturating_mul(disk.f_frsize),
                free: disk.f_bavail.saturating_mul(disk.f_frsize),
            },
        )
    }

    pub(crate) fn left(self) -> u64 {
        self.free.saturating_sub(KEPT_FREE.min(self.total / 10))
    }
}
