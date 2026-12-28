use acpc_core::diagnostics::{LogFields, log_error, redact_secrets};
use acpc_core::turn_queue::TurnOutcome;
use acpc_protocol::events::Event;
use axum::http::StatusCode;
use rust_i18n::t;
use serde_json::{Value, json};
use tokio::sync::OwnedSemaphorePermit;

use super::prepare::{PreparePromptRequest, prepare_prompt};
use super::prompt_run::{Reply, run_prompt};
use super::research::research;
use super::unattended::{allows_everything, let_run_without_asking, notes_in_memory};
use super::{TurnEnd, TurnRequest};
use crate::cloud_catalog::chat_turns::attempt_store::{mark_failed, mark_starting};
use crate::cloud_catalog::chat_turns::context;
use crate::cloud_catalog::chat_turns::effort_options::capture_effort_options;
use crate::cloud_catalog::chat_turns::live_turns::LiveTurn;
use crate::cloud_catalog::chat_turns::preview::WAITING;
use crate::cloud_catalog::store::{SummaryCommit, TurnBinding, TurnCommitMeta};
use crate::cloud_catalog::strings::{
    HOSTED_CHAT_ANSWER_EMPTY, HOSTED_CHAT_CAPACITY_NOT_CONFIGURED, HOSTED_CHAT_RUNTIME_UNAVAILABLE,
    HOSTED_CHAT_TURN_FAILED, REQUESTED_HOSTED_TARGET_UNAVAILABLE,
    REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
};
use crate::hosted_auth::HostedAuth;
use crate::hosted_runtime::{AgentPlace, AgentStart, HostedRuntime, ModelBudget, Offers, Target};
use crate::{ApiError, DetailedError};

struct Answered {
    text: String,
    activities: Vec<Value>,
    research: Vec<Event>,
    end: TurnEnd,
    binding: Option<TurnBinding>,
    summary: Option<SummaryCommit>,
}

impl Answered {
    fn without_reply(end: TurnEnd) -> Self {
        Self {
            text: String::new(),
            activities: Vec::new(),
            research: Vec::new(),
            end,
            binding: None,
            summary: None,
        }
    }
}

struct TurnPlace {
    _memory: AgentPlace,
    _turn_to_research: Option<OwnedSemaphorePermit>,
}

struct TurnWork {
    activities: Vec<Value>,
    research: Vec<Event>,
}

pub(crate) async fn run_turn(request: TurnRequest, live: LiveTurn) {
    let place = Box::pin(wait_for_place(&request, &live)).await;
    if place.is_err() && live.stop.host_stops() {
        return;
    }
    let answered = async {
        mark_starting(&request).await?;
        match place {
            Ok(place) => Box::pin(answer(&request, &live, place?)).await,
            Err(end) => Ok(Answered::without_reply(end)),
        }
    };
    let ended = match Box::pin(answered).await {
        Ok(answered) => save(&request, &live, answered).await,
        Err(refusal) => Err(refusal),
    };
    match ended {
        Ok((status, head, error)) => live.finish(status, head, error),
        Err(DetailedError(_, reason)) => {
            let _ = mark_failed(&request, &reason).await;
            live.finish("failed", request.after_seq, Some(reason));
        }
    }
}

async fn wait_for_place(
    request: &TurnRequest,
    live: &LiveTurn,
) -> Result<Result<TurnPlace, ApiError>, TurnEnd> {
    let waiting = async {
        let runtime = configured_runtime(&request.auth, &request.owner)?;
        let turn_to_research = match request.research {
            Some(_) => {
                live.status(WAITING);
                runtime.turn_to_research().await
            }
            None => None,
        };
        let choice =
            context::chosen_target(&request.catalog, runtime, &request.owner, request.chat).await?;
        let memory_mb = runtime
            .offers_for(&request.owner)
            .targets
            .get(&choice.harness)
            .ok_or(ApiError(
                StatusCode::CONFLICT,
                REQUESTED_HOSTED_TARGET_UNAVAILABLE,
            ))?
            .memory_mb;
        let place = runtime
            .places()
            .take(&request.owner, memory_mb, |ahead| live.wait_behind(ahead))
            .await;
        live.status("starting");
        Ok(TurnPlace {
            _memory: place,
            _turn_to_research: turn_to_research,
        })
    };
    Box::pin(live.stop.or_done(waiting)).await
}

async fn save(
    request: &TurnRequest,
    live: &LiveTurn,
    answered: Answered,
) -> Result<(&'static str, i64, Option<String>), DetailedError> {
    live.show_text(&answered.text);
    live.status("saving");
    let (status, last_event, error) = end_of_turn(request, answered.end);
    let work = TurnWork {
        activities: answered.activities,
        research: answered.research,
    };
    let head = request
        .catalog
        .commit_turn(
            &request.owner,
            request.chat,
            request.after_seq,
            turn_events(request, &answered.text, work, last_event),
            TurnCommitMeta {
                turn_id: request.turn_id,
                request_id: request.request_id,
                status,
                error: error.clone(),
                binding: answered.binding,
                summary: answered.summary,
            },
        )
        .await?;
    Ok((status, head, error))
}

fn end_of_turn(request: &TurnRequest, end: TurnEnd) -> (&'static str, Event, Option<String>) {
    let turn_id = Some(request.turn_id);
    match end {
        TurnEnd::Finished => ("saved", Event::PromptFinished { turn_id }, None),
        TurnEnd::Cancelled => {
            let turn_id = request.turn_id;
            ("cancelled", Event::PromptCancelled { turn_id }, None)
        }
        TurnEnd::Failed(reason) => {
            let reason = Some(reason);
            let event = Event::PromptFailed {
                turn_id,
                reason: reason.clone(),
            };
            ("failed", event, reason)
        }
    }
}

fn turn_events(
    request: &TurnRequest,
    answer: &str,
    work: TurnWork,
    last_event: Event,
) -> Vec<Event> {
    let prompt = Event::PromptSubmitted {
        text: request.text.clone(),
        turn_id: Some(request.turn_id),
        source_turn_id: None,
        steered: false,
        research: request.research.clone(),
    };
    let answer = (!answer.trim().is_empty()).then(|| {
        json!({
            "sessionUpdate": "agent_message_chunk",
            "messageId": request.turn_id,
            "content": {"type": "text", "text": answer},
        })
    });
    std::iter::once(prompt)
        .chain(
            work.activities
                .into_iter()
                .chain(answer)
                .map(|update| Event::AgentUpdate { update }),
        )
        .chain(work.research)
        .chain(std::iter::once(last_event))
        .collect()
}

pub(crate) fn configured_runtime<'a>(
    auth: &'a HostedAuth,
    owner: &str,
) -> Result<&'a HostedRuntime, ApiError> {
    let runtime = auth.runtime.as_ref().ok_or(ApiError(
        StatusCode::SERVICE_UNAVAILABLE,
        HOSTED_CHAT_RUNTIME_UNAVAILABLE,
    ))?;
    if !runtime.offers_for(owner).has_models() {
        return Err(ApiError(
            StatusCode::PAYLOAD_TOO_LARGE,
            HOSTED_CHAT_CAPACITY_NOT_CONFIGURED,
        ));
    }
    Ok(runtime)
}

async fn answer(
    request: &TurnRequest,
    live: &LiveTurn,
    _place: TurnPlace,
) -> Result<Answered, DetailedError> {
    let TurnRequest {
        auth,
        catalog,
        owner,
        chat,
        ..
    } = request;
    let runtime = configured_runtime(auth, owner)?;
    let lease = runtime.acquire_workspace(*chat).await?;
    let room = auth.space.room_for_chat(owner, *chat).await?;
    let snapshot =
        context::turn_snapshot(catalog, runtime, owner, *chat, request.after_seq).await?;
    let (target, model_budget) = resolve_target(&runtime.offers_for(owner), &snapshot)?;
    if let Some(asked) = &request.research {
        let agent = (&target, &snapshot.choice);
        let researched = Box::pin(research(request, asked, live, runtime, agent)).await?;
        return Ok(Answered {
            research: researched.events,
            ..Answered::without_reply(researched.end)
        });
    }
    let prepared = Box::pin(prepare_prompt(PreparePromptRequest {
        runtime,
        target: &target,
        model_budget: &model_budget,
        snapshot: &snapshot,
        user_text: &request.text,
        live,
    }))
    .await;
    let plan = match (prepared, live.stop.end()) {
        (_, Some(end)) => return Ok(Answered::without_reply(end)),
        (Ok(plan), None) => plan,
        (Err(DetailedError(StatusCode::BAD_GATEWAY, reason)), None) => {
            return Ok(Answered::without_reply(TurnEnd::Failed(reason)));
        }
        (Err(refusal), None) => return Err(refusal),
    };
    live.status("starting");
    let choice = &snapshot.choice;
    let start = runtime.start(AgentStart {
        workspace: Some((&lease, &room)),
        ..AgentStart::with_model(&target, &choice.model)
    });
    let mut session = match live.stop.or_done(Box::pin(start)).await {
        Ok(Ok(session)) => session,
        Ok(Err(error)) => {
            return Ok(Answered {
                summary: plan.summary,
                ..Answered::without_reply(TurnEnd::Failed(reason_of(&error)))
            });
        }
        Err(end) => return Ok(Answered::without_reply(end)),
    };
    if let Some(effort) = &choice.effort {
        acpc_core::apply_thought_level_if_available(&mut session, effort).await;
    }
    let_run_without_asking(&mut session).await;
    let broker = allows_everything(notes_in_memory(*chat).await?, *chat).await;
    capture_effort_options(&session, catalog, &choice.harness, &choice.model).await;
    let binding = TurnBinding {
        harness: choice.harness.clone(),
        model: choice.model.clone(),
        native_session_id: session.native_id.clone(),
    };
    live.status("generating");
    let reply = Box::pin(run_prompt(
        &mut session,
        &plan.prompt,
        Some(&broker),
        &live.stop,
        |text| {
            live.show_text(text);
        },
    ))
    .await;
    session.shutdown().await;
    let end = live.stop.end().unwrap_or_else(|| end_of_reply(&reply));
    let notices = plan
        .notice
        .into_iter()
        .chain(room.full)
        .map(|text| json!({"sessionUpdate": "notice", "message": text}));
    Ok(Answered {
        text: reply.text,
        activities: notices.chain(reply.activities).collect(),
        research: Vec::new(),
        end,
        binding: Some(binding),
        summary: plan.summary,
    })
}

fn end_of_reply(reply: &Reply) -> TurnEnd {
    match &reply.outcome {
        Ok(TurnOutcome::Finished) if reply.text.trim().is_empty() => {
            TurnEnd::Failed(t!(HOSTED_CHAT_ANSWER_EMPTY).into_owned())
        }
        Ok(TurnOutcome::Finished) => TurnEnd::Finished,
        Ok(TurnOutcome::Cancelled) => TurnEnd::Cancelled,
        Ok(TurnOutcome::Failed) => TurnEnd::Failed(
            reply
                .notices
                .as_deref()
                .map_or_else(|| t!(HOSTED_CHAT_TURN_FAILED).into_owned(), redact_secrets),
        ),
        Err(error) => TurnEnd::Failed(reason_of(error)),
    }
}

pub(super) fn reason_of(error: &anyhow::Error) -> String {
    let reason = format!("{error:#}");
    let failure = t!(HOSTED_CHAT_TURN_FAILED);
    log_error("host", &failure, &reason, &LogFields::new());
    redact_secrets(reason.trim())
}

fn resolve_target(
    offers: &Offers,
    snapshot: &context::TurnSnapshot,
) -> Result<(Target, ModelBudget), ApiError> {
    let target = offers
        .targets
        .get(&snapshot.choice.harness)
        .cloned()
        .ok_or(ApiError(
            StatusCode::CONFLICT,
            REQUESTED_HOSTED_TARGET_UNAVAILABLE,
        ))?;
    let model_budget = target
        .models
        .get(&snapshot.choice.model)
        .cloned()
        .ok_or(ApiError(
            StatusCode::CONFLICT,
            REQUESTED_MODEL_UNAVAILABLE_FOR_TARGET,
        ))?;
    Ok((target, model_budget))
}
