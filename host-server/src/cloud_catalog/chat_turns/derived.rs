use sha2::{Digest, Sha256};
#[derive(Clone)]
pub(crate) struct SummaryRecord {
    pub covered_seq: i64,
    pub summary: String,
}

pub(crate) fn revision_hash(
    instructions: &str,
    notes: &[(String, String)],
    harness: &str,
    model: &str,
    target: &crate::hosted_runtime::Target,
    budget: &crate::hosted_runtime::ModelBudget,
) -> String {
    let encoded = serde_json::to_string(&serde_json::json!({
        "instructions": instructions,
        "notes": notes,
        "harness": harness,
        "model": model,
        "target_image": target.image,
        "target_command": target.command,
        "target_args": target.args,
        "context_tokens": budget.context_tokens,
        "reserve_tokens": budget.reserve_tokens,
        "tokenizer": budget.tokenizer,
    }))
    .unwrap_or_default();
    format!("v2:{}", hex::encode(Sha256::digest(encoded.as_bytes())))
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
