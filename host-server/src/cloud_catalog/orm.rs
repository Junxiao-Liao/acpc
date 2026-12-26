#![cfg(feature = "cloud-catalog")]

use toasty::Model;
use toasty::schema::Model as _;

#[derive(Debug, Model)]
#[table = "chat_projects"]
#[key(owner, id)]
pub(crate) struct ChatProjectRow {
    pub(crate) owner: String,
    pub(crate) id: String,
    pub(crate) title: String,
    pub(crate) instructions: String,
    pub(crate) created_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "chats"]
#[key(owner, id)]
pub(crate) struct ChatRow {
    pub(crate) owner: String,
    pub(crate) id: String,
    pub(crate) project_id: Option<String>,
    pub(crate) title: String,
    pub(crate) created_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "chat_events"]
#[key(owner, chat_id, seq)]
pub(crate) struct ChatEventRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) seq: i64,
    pub(crate) payload: String,
}

#[derive(Debug, Model)]
#[table = "project_defaults"]
#[key(owner, project_id)]
pub(crate) struct ProjectDefaultRow {
    pub(crate) owner: String,
    pub(crate) project_id: String,
    pub(crate) default_harness: Option<String>,
    pub(crate) default_model: Option<String>,
}

#[derive(Debug, Model)]
#[table = "project_files"]
#[key(owner, project_id, id)]
pub(crate) struct ProjectFileRow {
    pub(crate) owner: String,
    pub(crate) project_id: String,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) content: String,
    pub(crate) created_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "chat_settings"]
#[key(owner, chat_id)]
pub(crate) struct ChatSettingRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) active_harness: String,
    pub(crate) active_model: Option<String>,
}

#[derive(Debug, Model)]
#[table = "chat_turn_index"]
#[key(owner, chat_id, turn_id)]
pub(crate) struct ChatTurnIndexRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) turn_id: String,
    pub(crate) start_seq: i64,
    pub(crate) end_seq: i64,
    pub(crate) answer_seq: i64,
    pub(crate) harness: Option<String>,
    pub(crate) model: Option<String>,
    pub(crate) native_session_id: Option<String>,
    pub(crate) index_version: i64,
}

#[derive(Debug, Model)]
#[table = "chat_turn_index_state"]
#[key(owner, chat_id)]
pub(crate) struct ChatTurnIndexStateRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) head: i64,
    pub(crate) index_hash: String,
    pub(crate) index_version: i64,
}

#[derive(Debug, Model)]
#[table = "chat_turn_bindings"]
#[key(owner, chat_id, seq)]
pub(crate) struct ChatTurnBindingRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) seq: i64,
    pub(crate) harness: String,
    pub(crate) model: String,
    pub(crate) native_session_id: String,
}

#[derive(Debug, Model)]
#[table = "chat_switch_bindings"]
#[key(owner, chat_id)]
pub(crate) struct ChatSwitchBindingRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) harness: String,
    pub(crate) model: String,
    pub(crate) native_session_id: String,
    pub(crate) updated_at_ms: i64,
}

pub(crate) const SUMMARY_VERSION: i64 = 3;

#[derive(Debug, Model)]
#[table = "chat_context_summaries"]
#[key(owner, chat_id)]
pub(crate) struct ChatContextSummaryRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) covered_seq: i64,
    pub(crate) harness: String,
    pub(crate) model: String,
    pub(crate) revision_hash: String,
    pub(crate) content_revision_hash: String,
    pub(crate) budget_profile_hash: String,
    pub(crate) budget_context_tokens: i64,
    pub(crate) budget_reserve_tokens: i64,
    pub(crate) summary_version: i64,
    pub(crate) summary: String,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "chat_prompt_attempts"]
#[key(owner, chat_id, request_id)]
pub(crate) struct ChatPromptAttemptRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) request_id: String,
    pub(crate) payload_hash: String,
    pub(crate) status: String,
    pub(crate) turn_id: Option<String>,
    pub(crate) text: Option<String>,
    pub(crate) head: Option<i64>,
    pub(crate) error: Option<String>,
    pub(crate) created_at_ms: i64,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "chat_creation_requests"]
#[key(owner, request_id)]
pub(crate) struct ChatCreationRequestRow {
    pub(crate) owner: String,
    pub(crate) request_id: String,
    pub(crate) chat_id: String,
}

#[derive(Debug, Model)]
#[table = "chat_control_preferences"]
#[key(owner, chat_id)]
pub(crate) struct ChatControlPreferenceRow {
    pub(crate) owner: String,
    pub(crate) chat_id: String,
    pub(crate) effort: Option<String>,
}

#[derive(Debug, Model)]
#[table = "hosted_effort_options"]
#[key(harness, model)]
pub(crate) struct HostedEffortOptionRow {
    pub(crate) harness: String,
    pub(crate) model: String,
    pub(crate) options: String,
    pub(crate) current_value: Option<String>,
    pub(crate) updated_at_ms: i64,
}

#[derive(Debug, Model)]
#[table = "ended_sign_ins"]
pub(crate) struct EndedSignInRow {
    #[key]
    pub(crate) id: String,
    pub(crate) expires_at: i64,
}

pub(crate) fn register(set: &mut toasty::ModelSet) {
    ChatProjectRow::register(set);
    ChatRow::register(set);
    ChatEventRow::register(set);
    ProjectDefaultRow::register(set);
    ProjectFileRow::register(set);
    ChatSettingRow::register(set);
    ChatTurnIndexRow::register(set);
    ChatTurnIndexStateRow::register(set);
    ChatTurnBindingRow::register(set);
    ChatSwitchBindingRow::register(set);
    ChatContextSummaryRow::register(set);
    ChatPromptAttemptRow::register(set);
    ChatCreationRequestRow::register(set);
    ChatControlPreferenceRow::register(set);
    HostedEffortOptionRow::register(set);
    EndedSignInRow::register(set);
}

pub(crate) fn models() -> toasty::ModelSet {
    let mut set = toasty::ModelSet::new();
    register(&mut set);
    set
}
