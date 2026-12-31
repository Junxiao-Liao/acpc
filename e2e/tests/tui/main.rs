#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a panic is how an E2E scenario reports a failed expectation"
)]

pub mod approvals;
pub mod boards;
pub mod bottom_bar;
pub mod bridge;
pub mod cli_progress;
pub mod commands;
pub mod forms;
pub mod history;
pub mod keys;
pub mod misc;
pub mod onboarding;
pub mod open_screens;
pub mod questions;
pub mod research;
pub mod selection;
pub mod tiers;
pub mod transcript;
pub mod tree;
pub mod workers;
