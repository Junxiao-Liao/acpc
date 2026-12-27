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
#[cfg(not(all(feature = "hosted", target_os = "linux")))]
pub(crate) const SERVER_FOLDER_REQUIRES_LINUX: &str = "cli.server_folder_requires_linux";
pub(crate) const GROUP_SERVER: &str = "cli.group_server";
pub(crate) const HELP_SETUP: &str = "cli.help_setup";
pub(crate) const HELP_SERVE: &str = "cli.help_serve";
pub(crate) const HELP_UPDATE: &str = "cli.help_update";
pub(crate) const HELP_RESTORE: &str = "cli.help_restore";
pub(crate) const HELP_SERVER_FOLDER: &str = "cli.help_server_folder";
#[cfg(all(feature = "hosted", target_os = "linux"))]
pub(crate) const HOSTED_RUNTIME_READY: &str = "cli.hosted_runtime_ready";
#[cfg(not(feature = "hosted"))]
pub(crate) const HOSTED_FEATURES_NOT_ENABLED: &str = "cli.hosted_features_not_enabled";
pub(crate) const HELP_LOG_FILE: &str = "cli.help_log_file";
pub(crate) const HELP_TRACE_ACP: &str = "cli.help_trace_acp";
pub(crate) const HELP_SHUTDOWN_ON_STDIN_EOF: &str = "cli.help_shutdown_on_stdin_eof";
pub(crate) const ABOUT: &str = "cli.about";
pub(crate) const AFTER_HELP: &str = "cli.after_help";
pub(crate) const GROUP_LOCAL: &str = "cli.group_local";
pub(crate) const GROUP_HOSTED: &str = "cli.group_hosted";
pub(crate) const HELP_WORKSPACE_ROOT: &str = "cli.help_workspace_root";
pub(crate) const HELP_DATA_DIR: &str = "cli.help_data_dir";
pub(crate) const HELP_SKILLS_DIR: &str = "cli.help_skills_dir";
pub(crate) const HELP_AUTH_CONFIG: &str = "cli.help_auth_config";
pub(crate) const HELP_WEB_APP: &str = "cli.help_web_app";
pub(crate) const HELP_AGENTS_CONFIG: &str = "cli.help_agents_config";
pub(crate) const HELP_CHECK_AGENTS_CONFIG: &str = "cli.help_check_agents_config";
pub(crate) const HELP_CHECK_HEALTH: &str = "cli.help_check_health";
pub(crate) const LOG_FILE_UNWRITABLE: &str = "cli.log_file_unwritable";
pub(crate) const HELP_SEND_TEST_MAIL: &str = "cli.help_send_test_mail";
pub(crate) const HELP_PORT: &str = "cli.help_port";
