use super::{
    DetailedError, FusionProfile, HostState, INVALID_PROFILE, Json, JsonRejection,
    PROFILE_DELETION_FAILED, PROFILE_NOT_FOUND, PROFILES_UNAVAILABLE, Path, PathRejection, State,
    StatusCode, json_body, path_value, t,
};

pub(crate) async fn list_profiles(
    State(state): State<HostState>,
) -> Result<Json<Vec<FusionProfile>>, DetailedError> {
    let profiles = state.store.list_profiles().await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PROFILES_UNAVAILABLE)
    })?;
    Ok(Json(profiles))
}

pub(crate) async fn save_profile(
    State(state): State<HostState>,
    name: Result<Path<String>, PathRejection>,
    body: Result<Json<FusionProfile>, JsonRejection>,
) -> Result<StatusCode, DetailedError> {
    let name = path_value(name)?;
    let mut profile = json_body(body)?;
    profile.name = name;
    state.store.save_profile(&profile).await.map_err(|error| {
        DetailedError::message(
            StatusCode::BAD_REQUEST,
            t!(INVALID_PROFILE, error = error).into_owned(),
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete_profile(
    State(state): State<HostState>,
    name: Result<Path<String>, PathRejection>,
) -> Result<StatusCode, DetailedError> {
    let name = path_value(name)?;
    let deleted = state.store.delete_profile(&name).await.map_err(|_| {
        DetailedError::message(StatusCode::INTERNAL_SERVER_ERROR, PROFILE_DELETION_FAILED)
    })?;
    if !deleted {
        return Err(DetailedError::message(
            StatusCode::NOT_FOUND,
            PROFILE_NOT_FOUND,
        ));
    }
    Ok(StatusCode::NO_CONTENT)
}
