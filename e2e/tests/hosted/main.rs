#![expect(
    clippy::expect_used,
    clippy::indexing_slicing,
    reason = "a panic is how an E2E scenario reports a failed expectation"
)]

pub mod auth;
#[cfg(target_os = "linux")]
pub mod cloud;
#[cfg(target_os = "linux")]
pub mod cloud_runtime;
pub mod config_files;
pub mod containers;
pub mod deployment;
pub mod health_and_log;
pub mod many_addresses;
pub mod podman_probe;
pub mod podman_runtime;
#[cfg(target_os = "linux")]
pub mod remote_works;
pub mod secret_chat_stress;
#[cfg(target_os = "linux")]
pub mod server_folder;
pub mod sign_ins;
pub mod stream_limits;
pub mod test_mail;
pub mod web_app;
