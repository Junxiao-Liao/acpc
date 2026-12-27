#[cfg(feature = "cloud-catalog")]
pub(super) const CATALOG_UNAVAILABLE: &str = "cloud.catalog_unavailable";
#[cfg(feature = "cloud-catalog")]
pub(super) const CHAT_NOT_FOUND: &str = "cloud.chat_not_found";
#[cfg(feature = "cloud-catalog")]
pub(super) const CHAT_CURSOR_CHANGED: &str = "cloud.chat_cursor_changed";
#[cfg(feature = "cloud-catalog")]
pub(super) const CHAT_CREATION_REQUEST_CONFLICT: &str = "cloud.chat_creation_request_conflict";
#[cfg(feature = "cloud-catalog")]
pub(super) const PROJECT_NOT_FOUND: &str = "cloud.project_not_found";
#[cfg(feature = "cloud-catalog")]
pub(super) const PROJECT_FILE_NOT_FOUND: &str = "cloud.project_file_not_found";
#[cfg(feature = "cloud-catalog")]
pub(super) const INVALID_CATALOG_PAGE: &str = "cloud.invalid_catalog_page";
#[cfg(feature = "cloud-catalog")]
pub(super) const INVALID_TITLE: &str = "cloud.invalid_title";
#[cfg(feature = "cloud-catalog")]
pub(super) const INVALID_DEFAULT_HARNESS: &str = "cloud.invalid_default_harness";
#[cfg(feature = "cloud-catalog")]
pub(super) const INVALID_DEFAULT_MODEL: &str = "cloud.invalid_default_model";
#[cfg(feature = "cloud-catalog")]
pub(super) const INVALID_FILE_NAME: &str = "cloud.invalid_file_name";
#[cfg(feature = "cloud-catalog")]
pub(super) const FILE_IS_EMPTY: &str = "cloud.file_is_empty";
#[cfg(feature = "cloud-catalog")]
pub(super) const FILE_TOO_LONG: &str = "cloud.file_too_long";
#[cfg(feature = "cloud-catalog")]
pub(super) const INSTRUCTIONS_TOO_LONG: &str = "cloud.instructions_too_long";
#[cfg(feature = "cloud-catalog")]
pub(super) const NOT_A_TEXT: &str = "cloud.not_a_text";
#[cfg(feature = "cloud-catalog")]
pub(super) const INVALID_CLOUD_CATALOG_PATH: &str = "cloud.invalid_cloud_catalog_path";
#[cfg(all(feature = "cloud-catalog", unix))]
pub(super) const CLOUD_CATALOG_DIRECTORY_MUST_BE_PRIVATE: &str =
    "cloud.cloud_catalog_directory_must_be_private";
#[cfg(feature = "cloud-catalog")]
pub(super) const HOSTED_RUNTIME_UNAVAILABLE: &str = "cloud.hosted_runtime_unavailable";

#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const CHAT_TURN_ALREADY_RUNNING: &str = "cloud.chat_turn_already_running";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const INVALID_CHAT_TURN: &str = "cloud.invalid_chat_turn";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const INVALID_HARNESS: &str = "cloud.invalid_harness";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const INVALID_MODEL: &str = "cloud.invalid_model";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const PROJECT_DEFAULT_MODEL_HAS_NO_HOSTED_TARGET: &str =
    "cloud.project_default_model_has_no_hosted_target";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_RUNTIME_UNAVAILABLE: &str = "cloud.hosted_chat_runtime_unavailable";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_CAPACITY_NOT_CONFIGURED: &str =
    "cloud.hosted_chat_capacity_not_configured";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_INPUT_EXCEEDS_CAPACITY: &str =
    "cloud.hosted_chat_input_exceeds_capacity";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_CONTEXT_EXCEEDS_CAPACITY: &str =
    "cloud.hosted_chat_context_exceeds_capacity";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_ANSWER_EMPTY: &str = "cloud.hosted_chat_answer_empty";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_TURN_FAILED: &str = "cloud.hosted_chat_turn_failed";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_TURN_SILENT: &str = "cloud.hosted_chat_turn_silent";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_TOO_MANY_STEPS: &str = "cloud.hosted_chat_too_many_steps";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_ATTEMPT_ALREADY_RUNNING: &str =
    "cloud.hosted_chat_attempt_already_running";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_ATTEMPT_NOT_FOUND: &str = "cloud.hosted_chat_attempt_not_found";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_ATTEMPT_HOST_RESTART: &str = "interrupted_by_host_restart";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_CHAT_ATTEMPT_SERVER_SHUTDOWN: &str = "server_shutdown";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const REQUEST_ID_INPUT_CONFLICT: &str = "cloud.request_id_input_conflict";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const REQUESTED_HOSTED_TARGET_UNAVAILABLE: &str =
    "cloud.requested_hosted_target_unavailable";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET: &str =
    "cloud.requested_model_unavailable_for_target";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_EFFORTS_NOT_READ: &str = "cloud.hosted_efforts_not_read";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_FILES_SHORTENED: &str = "cloud.hosted_files_shortened";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_PROMPT_TEMPLATE_INVALID: &str = "cloud.hosted_prompt_template_invalid";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_COMPACTION_NO_PROGRESS: &str = "cloud.hosted_compaction_no_progress";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_COMPACTION_RUNTIME_FAILED: &str = "cloud.hosted_compaction_runtime_failed";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const HOSTED_COMPACTION_FAILED: &str = "cloud.hosted_compaction_failed";
#[cfg(all(feature = "cloud-catalog", target_os = "linux"))]
pub(super) const CONFIGURED_MODEL_TOKENIZER_UNSUPPORTED: &str =
    "cloud.configured_model_tokenizer_unsupported";

#[cfg(not(feature = "cloud-catalog"))]
pub(super) const EMBEDDED_CLOUD_CATALOG_NOT_ENABLED: &str =
    "cloud.embedded_cloud_catalog_not_enabled";
pub(super) const ADMIN_NEEDS_DATABASE: &str = "config.admin_needs_database";
