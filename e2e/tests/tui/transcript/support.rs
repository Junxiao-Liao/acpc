pub use crate::commands::support::*;
pub use acpc_e2e::tui_support::{mouse_click, mouse_drag_rows};

pub const CTRL_O: &[u8] = b"\x0f";
pub const ALT_T: &[u8] = b"\x1bt";

pub fn screen_row(screen: &str, needle: &str) -> anyhow::Result<u16> {
    screen
        .lines()
        .position(|line| line.contains(needle))
        .map(|index| index as u16 + 1)
        .ok_or_else(|| anyhow::anyhow!("missing row containing {needle:?}:\n{screen}"))
}
