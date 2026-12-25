use acpc_core::{StaleTierSetup, TierSetup};

use super::{
    Deserialize, DetailedError, HostState, INVALID_SETTINGS, Json, JsonRejection, Map,
    SETTINGS_UNAVAILABLE, State, StatusCode, Value, json, json_body, t, with_changes,
};

#[derive(Deserialize)]
pub(crate) struct SaveTierSetupRequest {
    setup: Map<String, Value>,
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
    let request = json_body(body)?;
    save_changes(&state, request).await.map_err(|error| {
        let status = if error.is::<StaleTierSetup>() {
            StatusCode::CONFLICT
        } else {
            StatusCode::BAD_REQUEST
        };
        DetailedError::message(status, t!(INVALID_SETTINGS, error = error).into_owned())
    })?;
    stored_setup(&state).await.map(Json)
}

async fn save_changes(state: &HostState, request: SaveTierSetupRequest) -> anyhow::Result<()> {
    let stored = state.store.load_tier_setup().await?;
    let setup: TierSetup = with_changes(&stored, request.setup)?;
    state
        .store
        .save_tier_setup(setup, Vec::new(), Some(request.expected_revision))
        .await?;
    Ok(())
}

async fn stored_setup(state: &HostState) -> Result<Value, DetailedError> {
    let unavailable =
        |_| DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, SETTINGS_UNAVAILABLE);
    let setup = state.store.load_tier_setup().await.map_err(unavailable)?;
    let revision = setup.revision().map_err(unavailable)?;
    Ok(json!({ "setup": setup, "revision": revision }))
}
