use std::sync::{Arc, Mutex};

use acpc_protocol::events::SessionEvent;
use axum::http::StatusCode;
use tokio::sync::watch;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use crate::cloud_catalog::chat_turns::attempt_state::{
    ActiveAttempt, AttemptResult, DurableTurnData, Key, Preview, active, final_text, publish,
    wait_active,
};
use crate::cloud_catalog::chat_turns::attempt_store::{
    AttemptInsertion, committed_turn_events, fingerprint, insert_attempt, load_attempt, mark_failed,
};
use crate::cloud_catalog::store::{CloudCatalog, unavailable};
use crate::cloud_catalog::strings::{
    HOSTED_CHAT_ATTEMPT_FAILED, HOSTED_CHAT_ATTEMPT_OUTCOME_UNKNOWN, REQUEST_ID_INPUT_CONFLICT,
};
use crate::cloud_catalog::turn::{DurableTurn, DurableTurnRequest, TurnIdentity, TurnProgress};
use crate::cloud_catalog::turn_admission::{TurnAdmission, TurnPermit};
use crate::hosted_auth::HostedAuth;
use crate::mutation::commit;
use crate::{ApiError, DetailedError};

pub(crate) struct AttemptInput {
    pub auth: HostedAuth,
    pub catalog: CloudCatalog,
    pub admission: TurnAdmission,
    pub owner: String,
    pub chat: Uuid,
    pub text: String,
    pub after_seq: i64,
}

struct ActiveRun {
    key: Key,
    attempt: Arc<ActiveAttempt>,
    cancellation: CancellationToken,
}

fn activate(key: Key, preview: Preview) -> ActiveRun {
    let (sender, _) = watch::channel(preview);
    let cancellation = CancellationToken::new();
    let attempt = Arc::new(ActiveAttempt {
        updates: sender,
        result: Mutex::new(None),
        cancellation: cancellation.clone(),
    });
    active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key.clone(), Arc::clone(&attempt));
    ActiveRun {
        key,
        attempt,
        cancellation,
    }
}

fn unregister(key: &Key) {
    active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(key);
}

fn initial_preview(request_id: Option<Uuid>, turn_id: Uuid, after_seq: i64) -> Preview {
    Preview {
        status: "starting",
        request_id,
        turn_id: Some(turn_id),
        text: None,
        head: Some(after_seq),
        error: None,
    }
}

fn progress_publisher(
    owner: String,
    chat: Uuid,
    turn_id: Uuid,
    after_seq: i64,
    request_id: Option<Uuid>,
    attempt: Arc<ActiveAttempt>,
) -> TurnProgress {
    Arc::new(move |status, text| {
        publish(
            &owner,
            chat,
            &attempt,
            Preview {
                status: match status {
                    "starting" => "starting",
                    "compacting" => "compacting",
                    "generating" => "generating",
                    "saving" => "saving",
                    _ => "unknown",
                },
                request_id,
                turn_id: Some(turn_id),
                text: text.map(crate::cloud_catalog::store_helpers::truncate_utf8_preview),
                head: Some(after_seq),
                error: None,
            },
        );
    })
}

fn saved_preview(request_id: Option<Uuid>, turn_id: Uuid, events: &[SessionEvent]) -> Preview {
    Preview {
        status: "saved",
        request_id,
        turn_id: Some(turn_id),
        text: final_text(events).map(crate::cloud_catalog::store_helpers::truncate_utf8_preview),
        head: events.last().map(|event| event.seq),
        error: None,
    }
}

fn failed_preview(request_id: Option<Uuid>, turn_id: Uuid, after_seq: i64, error: &str) -> Preview {
    Preview {
        status: "failed",
        request_id,
        turn_id: Some(turn_id),
        text: None,
        head: Some(after_seq),
        error: Some(error.to_owned()),
    }
}

pub(crate) async fn submit_attempt(
    input: AttemptInput,
    request_id: Option<Uuid>,
) -> Result<DurableTurn, DetailedError> {
    let fingerprint = fingerprint(&input.text, input.after_seq);
    let Some(request_id) = request_id else {
        input
            .catalog
            .validate_turn_admission(&input.owner, input.chat, input.after_seq)
            .await?;
        let permit = input.admission.try_acquire(&input.owner, input.chat)?;
        let identity = TurnIdentity::fresh(None);
        return Box::pin(commit(Box::pin(run_direct_attempt(
            input, identity, permit,
        ))))
        .await;
    };
    match load_attempt(&input.catalog, &input.owner, input.chat, request_id).await? {
        Some(row) if row.payload_hash != fingerprint => {
            return Err(ApiError(StatusCode::CONFLICT, REQUEST_ID_INPUT_CONFLICT).into());
        }
        Some(row) if row.status == "saved" => {
            let turn_id = row.turn_id.ok_or_else(unavailable)?;
            let events =
                committed_turn_events(&input.catalog, &input.owner, input.chat, turn_id).await?;
            return Ok(DurableTurn { events });
        }
        Some(row) if row.status == "failed" => {
            return Err(earlier_failure(row.error));
        }
        Some(_) => {
            let key = (input.owner.clone(), input.chat, request_id);
            let active = active()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&key)
                .cloned();
            let Some(active) = active else {
                return Err(
                    ApiError(StatusCode::CONFLICT, HOSTED_CHAT_ATTEMPT_OUTCOME_UNKNOWN).into(),
                );
            };
            return wait_active(active).await.map(|data| DurableTurn {
                events: data.events,
            });
        }
        None => {}
    }
    input
        .catalog
        .validate_turn_admission(&input.owner, input.chat, input.after_seq)
        .await?;
    let permit = input.admission.try_acquire(&input.owner, input.chat)?;
    commit(async move { start_attempt(input, request_id, fingerprint, permit).await }).await
}

fn earlier_failure(reason: Option<String>) -> DetailedError {
    DetailedError::message(
        StatusCode::CONFLICT,
        reason.unwrap_or_else(|| HOSTED_CHAT_ATTEMPT_FAILED.to_owned()),
    )
}

async fn run_direct_attempt(
    input: AttemptInput,
    identity: TurnIdentity,
    permit: TurnPermit,
) -> Result<DurableTurn, DetailedError> {
    let AttemptInput {
        auth,
        catalog,
        admission,
        owner,
        chat,
        text,
        after_seq,
    } = input;
    let turn_id = identity.turn_id;
    let key = (owner.clone(), chat, identity.request_id.unwrap_or(turn_id));
    let run = activate(
        key,
        initial_preview(identity.request_id, turn_id, after_seq),
    );
    let progress = progress_publisher(
        owner.clone(),
        chat,
        turn_id,
        after_seq,
        identity.request_id,
        Arc::clone(&run.attempt),
    );
    let result = Box::pin(crate::cloud_catalog::turn::execute_durable_turn(
        DurableTurnRequest {
            auth,
            catalog,
            admission,
            owner: owner.clone(),
            id: chat,
            user_text: text,
            after_seq,
            identity,
            permit,
            progress: Some(progress),
            shutdown: run.cancellation.clone(),
        },
    ))
    .await;
    match &result {
        Ok(turn) => publish(
            &owner,
            chat,
            &run.attempt,
            saved_preview(None, turn_id, &turn.events),
        ),
        Err(error) => publish(
            &owner,
            chat,
            &run.attempt,
            failed_preview(None, turn_id, after_seq, &error.1),
        ),
    }
    unregister(&run.key);
    result
}

async fn start_attempt(
    input: AttemptInput,
    request_id: Uuid,
    fingerprint: String,
    permit: TurnPermit,
) -> Result<DurableTurn, DetailedError> {
    let AttemptInput {
        auth,
        catalog,
        admission,
        owner,
        chat,
        text,
        after_seq,
    } = input;
    let identity = TurnIdentity::fresh(Some(request_id));
    insert_attempt(
        &catalog,
        &owner,
        chat,
        AttemptInsertion {
            request_id,
            fingerprint,
            head: after_seq,
            turn_id: identity.turn_id,
        },
    )
    .await?;
    let key = (owner.clone(), chat, request_id);
    let run = activate(
        key,
        initial_preview(Some(request_id), identity.turn_id, after_seq),
    );
    let waiting = Arc::clone(&run.attempt);
    let input = AttemptInput {
        auth,
        catalog,
        admission,
        owner,
        chat,
        text,
        after_seq,
    };
    tokio::spawn(run_attempt_task(input, identity, permit, run));
    wait_active(waiting).await.map(|data| DurableTurn {
        events: data.events,
    })
}

async fn run_attempt_task(
    input: AttemptInput,
    identity: TurnIdentity,
    permit: TurnPermit,
    run: ActiveRun,
) {
    let AttemptInput {
        auth,
        catalog,
        admission,
        owner,
        chat,
        text,
        after_seq,
    } = input;
    let request_id = identity.request_id;
    let turn_id = identity.turn_id;
    let progress = progress_publisher(
        owner.clone(),
        chat,
        turn_id,
        after_seq,
        request_id,
        Arc::clone(&run.attempt),
    );
    let result = Box::pin(crate::cloud_catalog::turn::execute_durable_turn(
        DurableTurnRequest {
            auth,
            catalog: catalog.clone(),
            admission,
            owner: owner.clone(),
            id: chat,
            user_text: text,
            after_seq,
            identity,
            permit,
            progress: Some(progress),
            shutdown: run.cancellation.clone(),
        },
    ))
    .await;
    *run_attempt_result(&run) = Some(match &result {
        Ok(turn) => Ok(DurableTurnData {
            events: turn.events.clone(),
        }),
        Err(error) => Err(error.clone()),
    });
    match result {
        Ok(turn) => {
            publish(
                &owner,
                chat,
                &run.attempt,
                saved_preview(request_id, turn_id, &turn.events),
            );
        }
        Err(error) => {
            if let Some(request_id) = request_id {
                let _ = mark_failed(&catalog, &owner, chat, request_id, &error.1).await;
            }
            publish(
                &owner,
                chat,
                &run.attempt,
                failed_preview(request_id, turn_id, after_seq, &error.1),
            );
        }
    }
    unregister(&run.key);
}

fn run_attempt_result(run: &ActiveRun) -> std::sync::MutexGuard<'_, Option<AttemptResult>> {
    run.attempt
        .result
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}
