#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::panic,
    reason = "a panic is how an E2E scenario reports a failed expectation"
)]

pub mod approval_content;
pub mod approvals_and_posture;
pub mod command_line_texts;
pub mod db_concurrency;
pub mod db_migrations;
pub mod deep_research_oneshot;
pub mod diagnostics;
pub mod effort_defaults;
pub mod elicitation;
pub mod handoff;
pub mod native_delegation;
pub mod plain_session;
pub mod recovery;
pub mod semantic_handoff;
pub mod shutdown;
pub mod tier_setup_storage;
pub mod turns_and_steering;
