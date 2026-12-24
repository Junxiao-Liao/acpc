pub(crate) const AUTH_MODE_CANNOT_COMBINE_LOCAL: &str = "cli.auth_mode_cannot_combine_local";
pub(crate) const LOCAL_MODE_REQUIRES_WORKSPACE_ROOT: &str =
    "cli.local_mode_requires_workspace_root";
#[cfg(all(feature = "hosted", not(target_os = "linux")))]
pub(crate) const SECRET_CHAT_HOSTING_REQUIRES_LINUX: &str =
    "cli.secret_chat_hosting_requires_linux";
#[cfg(all(feature = "hosted", not(target_os = "linux")))]
pub(crate) const HOSTED_RUNTIME_CHECKS_REQUIRE_LINUX: &str =
    "cli.hosted_runtime_checks_require_linux";
pub(crate) const OPERATOR_TOKEN_LINE_TOO_LONG: &str = "cli.operator_token_line_too_long";
pub(crate) const OPERATOR_TOKEN_INVALID: &str = "cli.operator_token_invalid";
pub(crate) const INVALID_WORKSPACE_ROOT: &str = "cli.invalid_workspace_root";
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub(crate) const HOSTED_RUNTIME_READY: &str = "cli.hosted_runtime_ready";
#[cfg(not(feature = "hosted"))]
pub(crate) const HOSTED_FEATURES_NOT_ENABLED: &str = "cli.hosted_features_not_enabled";
pub(crate) const HELP_LOG_FILE: &str = "cli.help_log_file";
pub(crate) const HELP_TRACE_ACP: &str = "cli.help_trace_acp";
pub(crate) const HELP_SHUTDOWN_ON_STDIN_EOF: &str = "cli.help_shutdown_on_stdin_eof";
