use sha2::{Digest, Sha256};

#[derive(Clone)]
pub(crate) struct SummaryRecord {
    pub covered_seq: i64,
    pub summary: String,
}

pub(crate) fn content_revision_hash(
    instructions: &str,
    notes: &[(String, String)],
    covered_seq: i64,
) -> String {
    let encoded = serde_json::to_string(&serde_json::json!({
        "instructions": instructions,
        "notes": notes,
        "history_prefix_seq": covered_seq,
    }))
    .unwrap_or_default();
    format!(
        "content-v1:{}",
        hex::encode(Sha256::digest(encoded.as_bytes()))
    )
}

pub(crate) fn budget_profile_hash(budget: &crate::hosted_runtime::ModelBudget) -> String {
    budget_profile_values(budget.context_tokens, budget.reserve_tokens)
}

pub(crate) fn budget_profile_values(context_tokens: usize, reserve_tokens: usize) -> String {
    let encoded = serde_json::to_string(&serde_json::json!({
        "context_tokens": context_tokens,
        "reserve_tokens": reserve_tokens,
    }))
    .unwrap_or_default();
    format!(
        "budget-v1:{}",
        hex::encode(Sha256::digest(encoded.as_bytes()))
    )
}

pub(crate) fn expanded_budget_compatible(
    summarized_context_tokens: usize,
    summarized_reserve_tokens: usize,
    current: &crate::hosted_runtime::ModelBudget,
) -> bool {
    let summarized = summarized_context_tokens.saturating_sub(summarized_reserve_tokens);
    let current = current
        .context_tokens
        .saturating_sub(current.reserve_tokens);
    summarized > 0 && current >= summarized
}

pub(crate) fn index_row_hash(
    previous: &str,
    turn_id: &str,
    seqs: (i64, i64, i64),
    harness: Option<&str>,
    model: Option<&str>,
    native_session_id: Option<&str>,
) -> String {
    let encoded = serde_json::to_string(&serde_json::json!([
        previous,
        turn_id,
        seqs.0,
        seqs.1,
        seqs.2,
        harness,
        model,
        native_session_id,
    ]))
    .unwrap_or_default();
    hex::encode(Sha256::digest(encoded.as_bytes()))
}
