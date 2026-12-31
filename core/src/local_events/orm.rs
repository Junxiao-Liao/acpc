use toasty::Model;
use toasty::schema::Model as _;

#[derive(Debug, Model)]
#[table = "sessions"]
pub(crate) struct SessionRow {
    #[key]
    pub(crate) logical_session_id: String,
    pub(crate) cwd: String,
    pub(crate) created_at_ms: i64,
    pub(crate) last_activity_ms: i64,
    pub(crate) parent_session_id: Option<String>,
    pub(crate) fork_seq: Option<i64>,
    pub(crate) title: Option<String>,
}

#[derive(Debug, Model)]
#[table = "session_events"]
#[key(logical_session_id, seq)]
pub(crate) struct SessionEventRow {
    pub(crate) logical_session_id: String,
    pub(crate) seq: i64,
    pub(crate) kind: String,
    pub(crate) payload: String,
}

#[derive(Debug, Model)]
#[table = "session_history_checkpoints"]
pub(crate) struct SessionHistoryCheckpointRow {
    #[key]
    pub(crate) logical_session_id: String,
    pub(crate) version: i64,
    pub(crate) floor: i64,
    pub(crate) head: i64,
    pub(crate) state_json: String,
    pub(crate) facts_json: String,
    pub(crate) checksum: String,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "harnesses"]
pub(crate) struct HarnessRow {
    #[key]
    pub(crate) harness_id: String,
    pub(crate) command: String,
    pub(crate) consumer_subscription: bool,
    pub(crate) login_command: Option<String>,
    pub(crate) default_model: Option<String>,
    pub(crate) created_at_ms: i64,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "harness_models"]
#[key(harness_id, model_id)]
pub(crate) struct HarnessModelRow {
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) position: i64,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Model)]
#[table = "harness_effort_options"]
#[key(harness_id, position)]
pub(crate) struct HarnessEffortOptionRow {
    pub(crate) harness_id: String,
    pub(crate) position: i64,
    pub(crate) option_value: String,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) option_group: Option<String>,
}

#[derive(Debug, Model)]
#[table = "harness_model_effort_options"]
#[key(harness_id, model_id, position)]
pub(crate) struct HarnessModelEffortOptionRow {
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) position: i64,
    pub(crate) option_value: String,
    pub(crate) name: String,
    pub(crate) description: Option<String>,
    pub(crate) option_group: Option<String>,
}

#[derive(Debug, Model)]
#[table = "harness_model_effort_probes"]
#[key(harness_id, model_id)]
pub(crate) struct HarnessModelEffortProbeRow {
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) probed_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "harness_model_effort"]
#[key(harness_id, model_id)]
pub(crate) struct HarnessModelEffortRow {
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) thought_level: String,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "tier_model_preferences"]
#[key(tier, harness_id)]
pub(crate) struct TierModelPreferenceRow {
    pub(crate) tier: String,
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "tier_model_effort"]
#[key(tier, harness_id, model_id)]
pub(crate) struct TierModelEffortRow {
    pub(crate) tier: String,
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) thought_level: String,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "harness_args"]
#[key(harness_id, position)]
pub(crate) struct HarnessArgRow {
    pub(crate) harness_id: String,
    pub(crate) position: i64,
    pub(crate) value: String,
}

#[derive(Debug, Model)]
#[table = "harness_env"]
#[key(harness_id, env_key)]
pub(crate) struct HarnessEnvRow {
    pub(crate) harness_id: String,
    pub(crate) env_key: String,
    pub(crate) env_value: String,
}

#[derive(Debug, Model)]
#[table = "harness_login_args"]
#[key(harness_id, position)]
pub(crate) struct HarnessLoginArgRow {
    pub(crate) harness_id: String,
    pub(crate) position: i64,
    pub(crate) value: String,
}

#[derive(Debug, Model)]
#[table = "local_settings"]
pub(crate) struct LocalSettingsRow {
    #[key]
    pub(crate) id: i64,
    pub(crate) tier_mode: String,
    pub(crate) lead_harness_id: Option<String>,
    pub(crate) lead_model_id: Option<String>,
    pub(crate) allow_automated_workers: bool,
    pub(crate) layering_policy: String,
    pub(crate) theme: String,
    pub(crate) approval_mode: String,
    pub(crate) handoff_summarize_harness_id: Option<String>,
    pub(crate) handoff_minimum_events: i64,
    pub(crate) bridge_origin: Option<String>,
    pub(crate) bridge_account: Option<String>,
    pub(crate) bridge_enabled: bool,
    pub(crate) delegation_timeout_secs: i64,
    pub(crate) delegation_include_session_brief: bool,
    pub(crate) storage_max_sessions: i64,
    pub(crate) storage_max_session_age_days: i64,
    pub(crate) storage_max_db_bytes: i64,
}

#[derive(Debug, Model)]
#[table = "subagent_assignments"]
pub(crate) struct SubagentAssignmentRow {
    #[key]
    pub(crate) handle: String,
    pub(crate) session_id: String,
    pub(crate) parent_scope: String,
    pub(crate) tier: String,
    pub(crate) worker_name: String,
    pub(crate) spawn_seq: i64,
    pub(crate) harness_id: String,
    pub(crate) model_id: Option<String>,
    pub(crate) effort: Option<String>,
    pub(crate) candidate: Option<String>,
    pub(crate) native_session_id: Option<String>,
    pub(crate) task_text: String,
    pub(crate) attempt: i64,
    pub(crate) status: String,
    pub(crate) failure_kind: Option<String>,
    pub(crate) last_summary: Option<String>,
    pub(crate) outcome_consumed: bool,
    pub(crate) created_at_ms: i64,
    pub(crate) updated_at_ms: i64,
    pub(crate) ended_at_ms: Option<i64>,
    pub(crate) elapsed_ms: Option<i64>,
}

#[derive(Debug, Model)]
#[table = "subagent_tool_rights"]
#[key(handle, effect, tool)]
pub(crate) struct SubagentToolRightRow {
    pub(crate) handle: String,
    pub(crate) effect: String,
    pub(crate) tool: String,
}

#[derive(Debug, Model)]
#[table = "boards"]
pub(crate) struct BoardRow {
    #[key]
    pub(crate) board_id: String,
    pub(crate) session_id: String,
    pub(crate) name: String,
    pub(crate) lead_read_up_to: i64,
    pub(crate) created_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "board_members"]
pub(crate) struct BoardMemberRow {
    #[key]
    pub(crate) handle: String,
    pub(crate) board_id: String,
    pub(crate) read_up_to: i64,
}

#[derive(Debug, Model)]
#[table = "board_posts"]
#[key(board_id, number)]
pub(crate) struct BoardPostRow {
    pub(crate) board_id: String,
    pub(crate) number: i64,
    pub(crate) author: String,
    pub(crate) text: String,
    pub(crate) posted_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "board_post_recipients"]
#[key(board_id, number, member)]
pub(crate) struct BoardPostRecipientRow {
    pub(crate) board_id: String,
    pub(crate) number: i64,
    pub(crate) member: String,
    pub(crate) pushed: bool,
}

#[derive(Debug, Model)]
#[table = "additional_directories"]
pub(crate) struct AdditionalDirectoryRow {
    #[key]
    pub(crate) position: i64,
    pub(crate) path: String,
}

#[derive(Debug, Model)]
#[table = "fusion_profiles"]
pub(crate) struct FusionProfileRow {
    #[key]
    pub(crate) profile_name: String,
    pub(crate) tier_mode: String,
    pub(crate) lead_harness_id: String,
    pub(crate) lead_model_id: Option<String>,
    pub(crate) layering_policy: String,
}

#[derive(Debug, Model)]
#[table = "fusion_profile_candidates"]
#[key(profile_name, tier, position)]
pub(crate) struct FusionProfileCandidateRow {
    pub(crate) profile_name: String,
    pub(crate) tier: String,
    pub(crate) position: i64,
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) effort: String,
    pub(crate) intelligence: i64,
    pub(crate) note: String,
}

#[derive(Debug, Model)]
#[table = "tier_candidates"]
#[key(tier, position)]
pub(crate) struct TierCandidateRow {
    pub(crate) tier: String,
    pub(crate) position: i64,
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) effort: String,
    pub(crate) intelligence: i64,
    pub(crate) note: String,
}

#[derive(Debug, Model)]
#[table = "concurrency_limits"]
#[key(harness_id, model_id)]
pub(crate) struct ConcurrencyLimitRow {
    pub(crate) harness_id: String,
    pub(crate) model_id: String,
    pub(crate) max_concurrent: i64,
}

#[derive(Debug, Model)]
#[table = "acp_registry_agents"]
pub(crate) struct AcpRegistryAgentRow {
    #[key]
    pub(crate) agent_id: String,
    pub(crate) name: String,
    pub(crate) version: String,
    pub(crate) description: String,
    pub(crate) repository: Option<String>,
    pub(crate) website: Option<String>,
    pub(crate) binary_cmd: Option<String>,
    pub(crate) npx_package: Option<String>,
    pub(crate) uvx_package: Option<String>,
    pub(crate) synced_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "acp_registry_agent_args"]
#[key(agent_id, distribution_kind, position)]
pub(crate) struct AcpRegistryAgentArgRow {
    pub(crate) agent_id: String,
    pub(crate) distribution_kind: String,
    pub(crate) position: i64,
    pub(crate) value: String,
}

#[derive(Debug, Model)]
#[table = "prompt_history"]
pub(crate) struct PromptHistoryRow {
    #[key]
    #[auto]
    #[column("rowid")]
    pub(crate) rowid: i64,
    pub(crate) cwd: String,
    pub(crate) prompt: String,
    pub(crate) created_at_ms: i64,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    SessionRow::register(set);
    SessionEventRow::register(set);
    SessionHistoryCheckpointRow::register(set);
    HarnessRow::register(set);
    HarnessModelRow::register(set);
    HarnessEffortOptionRow::register(set);
    HarnessModelEffortOptionRow::register(set);
    HarnessModelEffortProbeRow::register(set);
    HarnessModelEffortRow::register(set);
    TierModelPreferenceRow::register(set);
    TierModelEffortRow::register(set);
    HarnessArgRow::register(set);
    HarnessEnvRow::register(set);
    HarnessLoginArgRow::register(set);
    LocalSettingsRow::register(set);
    SubagentAssignmentRow::register(set);
    SubagentToolRightRow::register(set);
    BoardRow::register(set);
    BoardMemberRow::register(set);
    BoardPostRow::register(set);
    BoardPostRecipientRow::register(set);
    AdditionalDirectoryRow::register(set);
    FusionProfileRow::register(set);
    FusionProfileCandidateRow::register(set);
    TierCandidateRow::register(set);
    ConcurrencyLimitRow::register(set);
    AcpRegistryAgentRow::register(set);
    AcpRegistryAgentArgRow::register(set);
    PromptHistoryRow::register(set);
}

pub(crate) fn models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    register(&mut set);
    set
}
