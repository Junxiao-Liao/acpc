pub(super) const PROCESS_EXITED_WITH_CODE: &str = "diagnostics.process_exited_with_code";
pub(super) const PROCESS_EXITED_WITHOUT_STATUS: &str = "diagnostics.process_exited_without_status";
pub(super) const CPU_PROFILE_IS_RUNNING: &str = "diagnostics.cpu_profile_is_running";
pub(super) const CPU_PROFILE_WITHOUT_LOG: &str = "diagnostics.cpu_profile_without_log";
#[cfg(not(unix))]
pub(super) const CPU_PROFILE_NOT_AVAILABLE: &str = "diagnostics.cpu_profile_not_available";
