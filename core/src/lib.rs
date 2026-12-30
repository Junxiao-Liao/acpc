rust_i18n::i18n!("locales");

pub mod acp_registry;
pub mod approvals;
mod bridge_messages;
pub mod db;
pub mod diagnostics;
mod failure;
pub mod handoff;
pub mod harness_login;
pub mod harness_probe;
pub mod live_session;
pub mod local_events;
pub mod model_effort;
pub mod orchestration;
pub mod peer;
pub mod private_fs;
pub mod prompts;
pub mod real_path;
pub mod registry;
pub mod research;
pub mod session;
mod session_controls;
mod session_delegation;
mod session_notice;
mod session_recovery;
pub mod skills;
pub mod slash_commands;
pub(crate) mod strings;
pub mod tier_preferences;
pub mod transport;
pub mod turn_queue;
pub mod worker_process;
pub mod workspace_file_scans;
pub mod workspace_files;

mod native_connection;
pub mod native_delegation;

pub use acp_registry::{
    CachedRegistryAgent, OFFICIAL_ACP_REGISTRY_URL, RegistryAgentCandidate,
    RegistryCatalogSnapshot, RegistryResolution, cached_registry_catalog,
    commands_on_this_computer, sync_official_registry,
};
pub use bridge_messages::{
    EncodedRegistration, add_unless_shortened, encode_bridge_event, encode_bridge_message,
    encode_bridge_registration, with_shorter_texts,
};
pub use failure::{
    harness_must_start_again, harness_was_lost, history_write_failed, login_required,
};
pub use harness_probe::{
    HarnessProbeResult, finds_program, probe_harness, probe_harness_auto,
    probe_harness_auto_for_model,
};
pub use live_session::{LiveSession, SettingChange};
pub use local_events::{
    EventSubscription, HarnessNameTaken, HarnessNotFound, LocalEventStore, SessionLease,
    SparseState, StaleTierSetup, TierPreferenceValues, UnsavedHistory,
};
pub use model_effort::{
    apply_thought_level_if_available, record_model_effort_options,
    record_session_model_effort_options, restore_remembered_thought_level_for_tier,
};
pub use native_connection::{NativeConnection, NativeSessionList, NewSession};
pub use peer::Peer;
pub use registry::{
    ActiveOrchestration, ConcurrencyLimit, DEFAULT_INTELLIGENCE, DelegationPolicy, FusionProfile,
    HandoffPolicy, Harness, HarnessDefaults, HarnessDeletionImpact, LocalSettings,
    MAX_INTELLIGENCE, MAX_NOTE_CHARACTERS, Registry, StorageSettings, TierCandidate, TierMode,
    TierSetup, default_data_dir, validate_harness_id, validate_profile_name,
};
pub use session::{SavedLeadChoices, Session};
pub use session_recovery::{
    ReopenedSession, SavedSession, record_harness_loss, reopen_saved_session,
};
pub use tier_preferences::DEFAULT_MODEL_EFFORT_KEY;
pub use transport::connect_process;
