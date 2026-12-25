use serde_json::{Value, json};

pub(super) fn own_session_update(params: &Value, native_id: &str) -> Option<Value> {
    let addressed = params.get("sessionId").and_then(Value::as_str) == Some(native_id);
    let update = params.get("update").filter(|value| value.is_object())?;
    addressed.then(|| with_current_plan_form(update.clone()))
}

fn with_current_plan_form(mut update: Value) -> Value {
    let is_v1_plan = update.get("sessionUpdate").and_then(Value::as_str) == Some("plan");
    if is_v1_plan
        && let Some(fields) = update.as_object_mut()
        && let Some(entries) = fields.remove("entries")
    {
        fields.insert("sessionUpdate".to_owned(), json!("plan_update"));
        fields.insert("plan".to_owned(), json!({ "entries": entries }));
    }
    update
}
