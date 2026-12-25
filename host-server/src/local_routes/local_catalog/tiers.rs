use acpc_core::{StaleTierSetup, TierSetup};

use super::{
    Deserialize, DetailedError, HostState, INVALID_SETTINGS, Json, JsonRejection,
    SETTINGS_UNAVAILABLE, State, StatusCode, Value, json, json_body, t,
};

#[derive(Deserialize)]
pub(crate) struct SaveTierSetupRequest {
    setup: TierSetup,
    expected_revision: String,
}

pub(crate) async fn tier_setup(
    State(state): State<HostState>,
) -> Result<Json<Value>, DetailedError> {
    stored_setup(&state).await.map(Json)
}

pub(crate) async fn save_tier_setup(
    State(state): State<HostState>,
    body: Result<Json<SaveTierSetupRequest>, JsonRejection>,
) -> Result<Json<Value>, DetailedError> {
    let SaveTierSetupRequest {
        setup,
        expected_revision,
    } = json_body(body)?;
    state
        .store
        .save_tier_setup(setup, Vec::new(), Some(expected_revision))
        .await
        .map_err(|error| {
            let status = if error.is::<StaleTierSetup>() {
                StatusCode::CONFLICT
            } else {
                StatusCode::BAD_REQUEST
            };
            DetailedError::message(status, t!(INVALID_SETTINGS, error = error).into_owned())
        })?;
    stored_setup(&state).await.map(Json)
}

async fn stored_setup(state: &HostState) -> Result<Value, DetailedError> {
    let unavailable =
        |_| DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE);
    let setup = state.store.load_tier_setup().await.map_err(unavailable)?;
    let revision = setup.revision().map_err(unavailable)?;
    Ok(json!({ "setup": setup, "revision": revision }))
}
