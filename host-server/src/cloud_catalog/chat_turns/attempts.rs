use axum::http::StatusCode;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::attempt_store::{fingerprint, insert_attempt, load_attempt};
use crate::cloud_catalog::chat_turns::preview::{AttemptState, Preview};
use crate::cloud_catalog::strings::REQUEST_ID_INPUT_CONFLICT;
use crate::cloud_catalog::turn::{TurnRequest, configured_runtime, run_turn};

pub(crate) async fn accept(request: TurnRequest) -> Result<AttemptState, ApiError> {
    let TurnRequest {
        auth,
        catalog,
        owner,
        chat,
        after_seq,
        request_id,
        turn_id,
        ..
    } = &request;
    if let Some(known) = load_attempt(catalog, owner, *chat, *request_id).await? {
        if known.payload_hash != fingerprint(&request) {
            return Err(ApiError(StatusCode::CONFLICT, REQUEST_ID_INPUT_CONFLICT));
        }
        let running = catalog.live_turns.state(owner, *chat, *request_id);
        return Ok(running.unwrap_or_else(|| known.into()));
    }
    configured_runtime(auth)?;
    catalog
        .validate_turn_admission(owner, *chat, *after_seq)
        .await?;
    let live = match catalog
        .live_turns
        .begin(owner, *chat, Preview::starting(&request))
    {
        Ok(live) => live,
        Err(refusal) => {
            return catalog
                .live_turns
                .state(owner, *chat, *request_id)
                .ok_or(refusal);
        }
    };
    insert_attempt(&request).await?;
    let accepted = AttemptState {
        status: "starting",
        request_id: Some(*request_id),
        turn_id: Some(*turn_id),
        head: Some(*after_seq),
        error: None,
        prompt: None,
    };
    tokio::spawn(run_turn(request, live));
    Ok(accepted)
}
