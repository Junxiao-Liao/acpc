use super::{
    DetailedError, HostState, INVALID_SETTINGS, Json, JsonRejection, LocalSettings,
    SETTINGS_UNAVAILABLE, State, StatusCode, Value, json_body, t,
};
use serde_json::Map;

pub(crate) async fn get_settings(
    State(state): State<HostState>,
) -> Result<Json<LocalSettings>, DetailedError> {
    let settings = state.store.load_settings().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE)
    })?;
    Ok(Json(settings))
}

pub(crate) async fn save_settings(
    State(state): State<HostState>,
    body: Result<Json<Map<String, Value>>, JsonRejection>,
) -> Result<StatusCode, DetailedError> {
    let changes = json_body(body)?;
    state
        .store
        .update_settings(|settings| {
            *settings = with_changes(settings, changes)?;
            Ok(())
        })
        .await
        .map_err(|error| {
            DetailedError::message(
                StatusCode::BAD_REQUEST,
                t!(INVALID_SETTINGS, error = error).into_owned(),
            )
        })?;
    Ok(StatusCode::NO_CONTENT)
}

fn with_changes(
    settings: &LocalSettings,
    changes: Map<String, Value>,
) -> anyhow::Result<LocalSettings> {
    let mut fields = match serde_json::to_value(settings)? {
        Value::Object(fields) => fields,
        _ => Map::new(),
    };
    fields.extend(changes);
    Ok(serde_json::from_value(Value::Object(fields))?)
}
