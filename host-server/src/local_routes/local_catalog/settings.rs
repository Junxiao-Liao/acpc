use super::{
    DetailedError, HostState, INVALID_SETTINGS, Json, JsonRejection, LocalSettings,
    SETTINGS_UNAVAILABLE, State, StatusCode, json_body, t,
};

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
    body: Result<Json<LocalSettings>, JsonRejection>,
) -> Result<StatusCode, DetailedError> {
    let settings = json_body(body)?;
    state
        .store
        .save_settings(&settings)
        .await
        .map_err(|error| {
            DetailedError::message(
                StatusCode::BAD_REQUEST,
                t!(INVALID_SETTINGS, error = error).into_owned(),
            )
        })?;
    Ok(StatusCode::NO_CONTENT)
}
