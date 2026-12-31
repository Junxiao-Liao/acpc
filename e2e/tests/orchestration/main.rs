#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a panic is how an E2E scenario reports a failed expectation"
)]

pub mod boards;
pub mod candidates;
pub mod channels;
pub mod failures;
pub mod fallback;
pub mod handed_over_answers;
pub mod ipc;
pub mod limits;
pub mod mcp_approval;
pub mod mcp_surface;
pub mod native_modes;
pub mod nested;
pub mod passed_up_reviews;
pub mod posture;
pub mod recovery;
pub mod registry_failure;
pub mod reliability;
pub mod research;
pub mod resume;
pub mod reviews;
pub mod session_context_brief;
pub mod shell_approval;
pub mod startup_cancel;
pub mod stress;
