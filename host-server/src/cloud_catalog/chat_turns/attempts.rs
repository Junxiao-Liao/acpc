use std::convert::Infallible;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use acpc_protocol::capabilities::ResearchDepth;
use axum::extract::rejection::{PathRejection, QueryRejection};
use axum::extract::{Extension, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::sse::{Event as SseEvent, KeepAlive, Sse};
use axum::response::{IntoResponse, Response};
use futures_util::stream;
use tokio::sync::watch;
use uuid::Uuid;

use crate::ApiError;
use crate::cloud_catalog::chat_turns::attempt_state::{
    ActiveAttempt, DurableTurnData, Preview, active, bounded_string, chat_channel, final_text,
    idle, publish, wait_active,
};
use crate::cloud_catalog::chat_turns::attempt_store::{
    committed_turn_events, fingerprint, insert_attempt, load_attempt, load_evidence, mark_failed,
};
use crate::cloud_catalog::store::CloudCatalog;
use crate::cloud_catalog::turn::{DurableTurn, TurnIdentity, TurnProgress};
use crate::cloud_catalog::turn_admission::{TurnAdmission, TurnPermit};
use crate::extract::{path_value, query_value};
use crate::hosted_auth::HostedAuth;
use crate::hosted_stream::StreamAccess;
use crate::mutation::commit;

#[allow(clippy::too_many_arguments)]
pub(crate) async fn submit_attempt(
    auth: HostedAuth,
    catalog: CloudCatalog,
    admission: TurnAdmission,
    owner: String,
    chat: Uuid,
    text: String,
    after_seq: i64,
    request_id: Option<Uuid>,
    research: Option<(ResearchDepth, String)>,
) -> Result<DurableTurn, ApiError> {
    let fingerprint = fingerprint(&text, after_seq, research.as_ref());
    let Some(request_id) = request_id else {
        catalog
            .validate_turn_admission(&owner, chat, after_seq)
            .await?;
        let permit = admission.try_acquire(&owner, chat)?;
        let identity = TurnIdentity::fresh(None, research.is_some());
        return commit(async move {
            run_direct_attempt(
                auth, catalog, admission, owner, chat, text, after_seq, identity, permit, research,
            )
            .await
        })
        .await;
    };
    match load_attempt(&catalog, &owner, chat, request_id).await? {
        Some(row) if row.payload_hash != fingerprint => {
            return Err(ApiError(
                StatusCode::CONFLICT,
                "request id was already used with different input",
            ));
        }
        Some(row) if row.status == "saved" => {
            let turn_id = row.turn_id.ok_or_else(unavailable)?;
            let events = committed_turn_events(&catalog, &owner, chat, turn_id).await?;
            let evidence = match (&research, row.evidence_id) {
                (Some(_), Some(evidence_id)) => Some(
                    load_evidence(&catalog, &owner, chat, evidence_id)
                        .await?
                        .ok_or_else(unavailable)?,
                ),
                _ => None,
            };
            return Ok(DurableTurn { events, evidence });
        }
        Some(row) if row.status == "failed" => {
            return Err(ApiError(StatusCode::CONFLICT, "hosted chat attempt failed"));
        }
        Some(_) => {
            let key = (owner.clone(), chat, request_id);
            let active = active()
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .get(&key)
                .cloned();
            let Some(active) = active else {
                return Err(ApiError(
                    StatusCode::CONFLICT,
                    "hosted chat attempt outcome is unknown",
                ));
            };
            return wait_active(active).await.map(|data| DurableTurn {
                events: data.events,
                evidence: data.evidence,
            });
        }
        None => {}
    }
    catalog
        .validate_turn_admission(&owner, chat, after_seq)
        .await?;
    let permit = admission.try_acquire(&owner, chat)?;
    commit(async move {
        start_attempt(
            auth,
            catalog,
            admission,
            owner,
            chat,
            text,
            after_seq,
            request_id,
            fingerprint,
            research,
            permit,
        )
        .await
    })
    .await
}

#[allow(clippy::too_many_arguments)]
async fn run_direct_attempt(
    auth: HostedAuth,
    catalog: CloudCatalog,
    admission: TurnAdmission,
    owner: String,
    chat: Uuid,
    text: String,
    after_seq: i64,
    identity: TurnIdentity,
    permit: TurnPermit,
    research: Option<(ResearchDepth, String)>,
) -> Result<DurableTurn, ApiError> {
    let key = (
        owner.clone(),
        chat,
        identity.request_id.unwrap_or(identity.turn_id),
    );
    let (sender, _) = watch::channel(Preview {
        status: "starting",
        request_id: identity.request_id,
        turn_id: Some(identity.turn_id),
        text: None,
        head: Some(after_seq),
        error: None,
    });
    let attempt = Arc::new(ActiveAttempt {
        updates: sender,
        result: Mutex::new(None),
    });
    active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key.clone(), Arc::clone(&attempt));
    let progress_attempt = Arc::clone(&attempt);
    let progress_owner = owner.clone();
    let progress_turn = identity.turn_id;
    let progress: TurnProgress = Arc::new(move |status, text| {
        publish(
            &progress_owner,
            chat,
            &progress_attempt,
            Preview {
                status: match status {
                    "starting" => "starting",
                    "compacting" => "compacting",
                    "generating" => "generating",
                    "saving" => "saving",
                    _ => "unknown",
                },
                request_id: None,
                turn_id: Some(progress_turn),
                text: text.map(bounded_string),
                head: Some(after_seq),
                error: None,
            },
        );
    });
    let result = crate::cloud_catalog::turn::execute_durable_turn(
        auth,
        catalog,
        admission,
        owner.clone(),
        chat,
        text,
        after_seq,
        identity,
        permit,
        Some(progress),
        research,
    )
    .await;
    match &result {
        Ok(turn) => publish(
            &owner,
            chat,
            &attempt,
            Preview {
                status: "saved",
                request_id: None,
                turn_id: Some(progress_turn),
                text: final_text(&turn.events).map(bounded_string),
                head: turn.events.last().map(|event| event.seq),
                error: None,
            },
        ),
        Err(error) => publish(
            &owner,
            chat,
            &attempt,
            Preview {
                status: "failed",
                request_id: None,
                turn_id: Some(progress_turn),
                text: None,
                head: Some(after_seq),
                error: Some(error.1.to_owned()),
            },
        ),
    }
    active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .remove(&key);
    result
}

#[allow(clippy::too_many_arguments)]
async fn start_attempt(
    auth: HostedAuth,
    catalog: CloudCatalog,
    admission: TurnAdmission,
    owner: String,
    chat: Uuid,
    text: String,
    after_seq: i64,
    request_id: Uuid,
    fingerprint: String,
    research: Option<(ResearchDepth, String)>,
    permit: TurnPermit,
) -> Result<DurableTurn, ApiError> {
    let identity = TurnIdentity::fresh(Some(request_id), research.is_some());
    insert_attempt(
        &catalog,
        &owner,
        chat,
        request_id,
        &fingerprint,
        after_seq,
        identity.turn_id,
        identity.evidence_id,
    )
    .await?;
    let key = (owner.clone(), chat, request_id);
    let (sender, _) = watch::channel(Preview {
        status: "starting",
        request_id: Some(request_id),
        turn_id: Some(identity.turn_id),
        text: None,
        head: Some(after_seq),
        error: None,
    });
    let attempt = Arc::new(ActiveAttempt {
        updates: sender,
        result: Mutex::new(None),
    });
    active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .insert(key.clone(), Arc::clone(&attempt));
    let run_catalog = catalog.clone();
    let run_owner = owner.clone();
    let run_attempt = Arc::clone(&attempt);
    let run_identity = identity.clone();
    tokio::spawn(async move {
        let progress: TurnProgress = {
            let owner = run_owner.clone();
            let attempt = Arc::clone(&run_attempt);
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
                        request_id: Some(request_id),
                        turn_id: Some(run_identity.turn_id),
                        text: text.map(bounded_string),
                        head: Some(after_seq),
                        error: None,
                    },
                );
            })
        };
        let result = crate::cloud_catalog::turn::execute_durable_turn(
            auth,
            run_catalog.clone(),
            admission,
            run_owner.clone(),
            chat,
            text,
            after_seq,
            identity,
            permit,
            Some(progress),
            research,
        )
        .await;
        *run_attempt
            .result
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(match &result {
            Ok(turn) => Ok(DurableTurnData {
                events: turn.events.clone(),
                evidence: turn.evidence.clone(),
            }),
            Err(error) => Err((error.0.as_u16(), error.1)),
        });
        match result {
            Ok(turn) => {
                publish(
                    &run_owner,
                    chat,
                    &run_attempt,
                    Preview {
                        status: "saved",
                        request_id: Some(request_id),
                        turn_id: Some(run_identity.turn_id),
                        text: final_text(&turn.events).map(bounded_string),
                        head: turn.events.last().map(|event| event.seq),
                        error: None,
                    },
                );
            }
            Err(error) => {
                let _ = mark_failed(&run_catalog, &run_owner, chat, request_id, error.1).await;
                publish(
                    &run_owner,
                    chat,
                    &run_attempt,
                    Preview {
                        status: "failed",
                        request_id: Some(request_id),
                        turn_id: Some(run_identity.turn_id),
                        text: None,
                        head: Some(after_seq),
                        error: Some(error.1.to_owned()),
                    },
                );
            }
        }
        active()
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(&key);
    });
    wait_active(attempt).await.map(|data| DurableTurn {
        events: data.events,
        evidence: data.evidence,
    })
}

#[derive(serde::Deserialize)]
pub(crate) struct AttemptQuery {
    request_id: Uuid,
}

pub(crate) async fn get_attempt(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
    query: Result<Query<AttemptQuery>, QueryRejection>,
) -> Result<axum::Json<Preview>, ApiError> {
    let owner = crate::hosted_auth::authenticated_email(&auth, &headers).await?;
    let chat = path_value(id)?;
    let query = query_value(query)?;
    if let Some(preview) = active_preview(&owner, chat, query.request_id) {
        return Ok(axum::Json(preview));
    }
    let row = load_attempt(&catalog, &owner, chat, query.request_id)
        .await?
        .ok_or(ApiError(
            StatusCode::NOT_FOUND,
            "hosted chat attempt not found",
        ))?;
    Ok(axum::Json(Preview {
        status: match row.status.as_str() {
            "saved" => "saved",
            "failed" => "failed",
            _ => "unknown",
        },
        request_id: Some(query.request_id),
        turn_id: row.turn_id,
        text: row.text,
        head: row.head,
        error: row.error,
    }))
}

fn active_preview(owner: &str, chat: Uuid, request_id: Uuid) -> Option<Preview> {
    active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .get(&(owner.to_owned(), chat, request_id))
        .map(|attempt| attempt.updates.borrow().clone())
}

pub(crate) async fn preview(
    State(auth): State<HostedAuth>,
    Extension(catalog): Extension<CloudCatalog>,
    headers: HeaderMap,
    id: Result<Path<Uuid>, PathRejection>,
) -> Result<Response, ApiError> {
    let access = StreamAccess::open(auth, &headers).await?;
    let owner = access.owner().to_owned();
    let chat = path_value(id)?;
    let head = latest_head(&catalog, &owner, chat).await?;
    catalog.validate_turn_admission(&owner, chat, head).await?;
    let receiver = chat_channel(&owner, chat).subscribe();
    let initial = latest_preview(&catalog, &owner, chat).await?;
    let stream = stream::unfold(
        (access, receiver, Some(initial)),
        |(access, mut receiver, initial)| async move {
            if let Some(preview) = initial {
                return Some((
                    Ok::<SseEvent, Infallible>(sse_event(preview)),
                    (access, receiver, None),
                ));
            }
            loop {
                tokio::select! {
                    changed = receiver.changed() => {
                        if changed.is_err() || !access.valid().await {
                            return None;
                        }
                        let preview = receiver.borrow().clone();
                        return Some((Ok(sse_event(preview)), (access, receiver, None)));
                    }
                    _ = tokio::time::sleep(Duration::from_secs(5)) => {
                        if !access.valid().await {
                            return None;
                        }
                    }
                }
            }
        },
    );
    Ok(Sse::new(stream)
        .keep_alive(
            KeepAlive::new()
                .interval(Duration::from_secs(15))
                .text("keepalive"),
        )
        .into_response())
}

fn sse_event(preview: Preview) -> SseEvent {
    SseEvent::default()
        .event("preview")
        .data(serde_json::to_string(&preview).unwrap_or_else(|_| "{}".to_owned()))
}

async fn latest_head(catalog: &CloudCatalog, owner: &str, chat: Uuid) -> Result<i64, ApiError> {
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let mut rows = connection
        .query(
            "SELECT COALESCE(MAX(seq), 0) FROM chat_events WHERE owner = ?1 AND chat_id = ?2",
            turso::params![owner.to_owned(), chat.to_string()],
        )
        .await
        .map_err(|_| unavailable())?;
    rows.next()
        .await
        .map_err(|_| unavailable())?
        .ok_or_else(unavailable)?
        .get(0)
        .map_err(|_| unavailable())
}

async fn latest_preview(
    catalog: &CloudCatalog,
    owner: &str,
    chat: Uuid,
) -> Result<Preview, ApiError> {
    let active_preview = active()
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|((active_owner, active_chat, _), _)| active_owner == owner && *active_chat == chat)
        .map(|(_, attempt)| attempt.updates.borrow().clone());
    if let Some(preview) = active_preview {
        return Ok(preview);
    }
    let connection = catalog.connection().await.map_err(|_| unavailable())?;
    let mut rows = connection
        .query(
            "SELECT request_id, status, turn_id, error, head, text FROM chat_prompt_attempts WHERE owner = ?1 AND chat_id = ?2 ORDER BY updated_at_ms DESC, request_id DESC LIMIT 1",
            turso::params![owner.to_owned(), chat.to_string()],
        )
        .await
        .map_err(|_| unavailable())?;
    let Some(row) = rows.next().await.map_err(|_| unavailable())? else {
        return Ok(idle());
    };
    let request: String = row.get(0).map_err(|_| unavailable())?;
    let status: String = row.get(1).map_err(|_| unavailable())?;
    let turn: Option<String> = crate::cloud_catalog::store::optional_text(&row, 2)?;
    let head = row.get(4).map_err(|_| unavailable())?;
    Ok(Preview {
        status: match status.as_str() {
            "saved" => "saved",
            "failed" => "failed",
            _ => "unknown",
        },
        request_id: Uuid::parse_str(&request).ok(),
        turn_id: turn.and_then(|value| Uuid::parse_str(&value).ok()),
        text: crate::cloud_catalog::store::optional_text(&row, 5)?,
        head,
        error: crate::cloud_catalog::store::optional_text(&row, 3)?,
    })
}

fn unavailable() -> ApiError {
    crate::cloud_catalog::store::unavailable()
}
