use rust_i18n::t;
use serde_json::Value;

use crate::strings::app;

pub(crate) fn awaited_slot(state: &Value) -> Option<String> {
    let limit = state.get("limit")?;
    let harness = limit.get("harnessId").and_then(Value::as_str)?;
    let max = limit.get("maxConcurrent").and_then(Value::as_u64)?;
    let agents = match limit.get("modelId").and_then(Value::as_str) {
        Some(model) => format!("{harness}/{model}"),
        None => harness.to_owned(),
    };
    Some(t!(app::WORKER_AWAITS_SLOT, agents = agents, max = max).into_owned())
}
