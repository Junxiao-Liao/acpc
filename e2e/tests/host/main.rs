#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a panic is how an E2E scenario reports a failed expectation"
)]

pub mod changed_candidates;
pub mod changed_delegation_setup;
pub mod changed_limits;
pub mod deep_research;
pub mod delegation_channels;
pub mod fd_churn;
pub mod file_search;
pub mod harness_readiness;
pub mod harness_rename;
pub mod local_process;
pub mod native_modes;
pub mod odd_harnesses;
pub mod questions;
pub mod released_harnesses;
pub mod settings;
pub mod stdio_acp;
pub mod steering;
pub mod streams;
pub mod stress_and_leaks;
pub mod switch;
