use std::sync::Arc;

use acpc_protocol::orchestration::Tier;
use anyhow::ensure;

use crate::failure::with_detail;
use crate::local_events::subagent_assignments::{
    STATUS_CANCELLED, STATUS_COMPLETED, SubagentAssignmentRecord,
};
use crate::orchestration::answer::{collect_answer, redact_text};
use crate::orchestration::compaction::LeadContextRelief;
use crate::orchestration::control::{
    AssignmentEntry, RuntimeOrchestration, SubagentControl, WorkerInvocation,
};
use crate::orchestration::fallback::{
    FallbackDirective, UnreadableDelegations, error_prompt, parse_fallback, results_prompt,
};
use crate::orchestration::join::{
    ContinuationContext, JoinProgress, continuation_prompt_with_steering,
};
use crate::orchestration::projection::{ProjectionMeta, ProjectionSender};
use crate::registry::{TierCandidate, candidate_that_ran};
use crate::research::AddedText;
use crate::session::{PromptSteering, Session};
use crate::turn_queue::CancellationOrigin;

pub(crate) struct PreparedRoot {
    pub control: SubagentControl,
    pub runtime: RuntimeOrchestration,
    pub prompt: String,
    pub fallback_enabled: bool,
    pub new_instructions: Option<String>,
    pub added_text: Arc<AddedText>,
}

pub(crate) async fn run_root(
    lead: &mut Session,
    prepared: PreparedRoot,
    root_scope: &str,
    sender: ProjectionSender,
    steering: Option<&mut PromptSteering>,
) -> anyhow::Result<()> {
    let runtime = prepared.runtime.clone();
    let added_text = Arc::clone(&prepared.added_text);
    let shared = prepared.control.shared();
    shared.set_added_text(Some(Arc::clone(&added_text)));
    if let Some(boards) = &runtime.boards {
        boards.lead_started(Arc::clone(&added_text));
    }
    let generation = prepared
        .control
        .activate(
            prepared.runtime,
            root_scope.to_owned(),
            Tier::Lead,
            sender.clone(),
        )
        .await;
    seed_recovered_outcomes(
        &prepared.control,
        &runtime,
        (Tier::Lead, root_scope),
        generation,
        &sender,
    )
    .await;
    let result = Box::pin(run_root_turn(RootTurnRequest {
        lead,
        first: &prepared.prompt,
        root_scope,
        generation,
        control: &prepared.control,
        sender: &sender,
        fallback_enabled: prepared.fallback_enabled,
        added_text: &added_text,
        steering,
    }))
    .await;
    added_text.close();
    if let Some(boards) = &runtime.boards {
        boards.lead_finished();
    }
    shared.set_added_text(None);
    prepared.control.deactivate().await;
    if result.is_err() {
        prepared
            .control
            .cancel_children(CancellationOrigin::ParentTurnEnded)
            .await;
    }
    result.map_err(|error| {
        let secrets = vec![
            prepared.control.token().to_owned(),
            prepared.control.endpoint().location,
        ];
        with_detail(&error, redact_text(&format!("{error:#}"), &secrets))
    })
}

pub(crate) async fn seed_recovered_outcomes(
    control: &SubagentControl,
    runtime: &RuntimeOrchestration,
    (tier, scope): (Tier, &str),
    generation: uuid::Uuid,
    sender: &ProjectionSender,
) {
    let records = match runtime
        .store
        .unconsumed_subagent_assignments(&runtime.logical_session_id, scope)
        .await
    {
        Ok(records) => records,
        Err(error) => {
            crate::diagnostics::log_error(
                "orchestration",
                "subagent_outcome_recovery_failed",
                "unconsumed subagent outcomes could not be loaded".to_owned(),
                &crate::diagnostics::LogFields::new().details(serde_json::json!({
                    "error": format!("{error:#}"),
                    "scope": scope,
                })),
            );
            return;
        }
    };
    if records.is_empty() {
        return;
    }
    let candidates = runtime
        .active
        .candidates_to_choose_from(runtime.active.tier_below(tier));
    let mut seeded = false;
    let shared = control.shared();
    let mut state = shared.state.lock().await;
    for record in records {
        if state
            .assignments
            .get(&record.handle)
            .is_some_and(AssignmentEntry::live)
        {
            continue;
        }
        let candidate = if candidates.is_empty() {
            None
        } else {
            record.candidate.clone().or_else(|| {
                candidate_that_ran(
                    candidates,
                    &record.harness_id,
                    record.model_id.as_deref(),
                    record.effort.as_deref(),
                )
                .map(TierCandidate::name)
            })
        };
        let entry = recovered_entry(record, candidate, scope, generation, sender);
        state.assignments.insert(entry.handle.clone(), entry);
        seeded = true;
    }
    drop(state);
    if seeded {
        control.shared().notify_changed();
    }
}

fn recovered_entry(
    record: SubagentAssignmentRecord,
    candidate: Option<String>,
    root_scope: &str,
    generation: uuid::Uuid,
    sender: &ProjectionSender,
) -> AssignmentEntry {
    let status = if record.status == STATUS_COMPLETED {
        acpc_protocol::orchestration::AssignmentOutcomeStatus::Done
    } else if record.status == STATUS_CANCELLED {
        acpc_protocol::orchestration::AssignmentOutcomeStatus::Cancelled
    } else {
        acpc_protocol::orchestration::AssignmentOutcomeStatus::Failed
    };
    let lifecycle = match status {
        acpc_protocol::orchestration::AssignmentOutcomeStatus::Done => {
            acpc_protocol::orchestration::AssignmentLifecycle::Done
        }
        acpc_protocol::orchestration::AssignmentOutcomeStatus::Failed => {
            acpc_protocol::orchestration::AssignmentLifecycle::Failed
        }
        acpc_protocol::orchestration::AssignmentOutcomeStatus::Cancelled => {
            acpc_protocol::orchestration::AssignmentLifecycle::Cancelled
        }
    };
    let elapsed_ms = record.working_time_ms();
    let failure_kind = record
        .failure_kind
        .as_deref()
        .and_then(acpc_protocol::orchestration::FailureKind::parse);
    let resumable = record.resumable();
    let resume_instruction = resumable
        .then(|| crate::orchestration::policy::resume_instruction(record.handle.as_str()))
        .and_then(Result::ok);
    let tier = acpc_protocol::orchestration::Tier::parse(&record.tier)
        .unwrap_or(acpc_protocol::orchestration::Tier::Worker);
    let meta = ProjectionMeta::child(root_scope, tier, &record.worker_name, record.spawn_seq)
        .with_execution(
            &record.harness_id,
            record.model_id.as_deref(),
            record.effort.as_deref(),
        )
        .with_native_session(record.native_session_id.as_deref());
    AssignmentEntry {
        handle: record.handle.clone(),
        worker: record.worker_name.clone(),
        candidate: candidate.clone(),
        parent_scope: root_scope.to_owned(),
        generation,
        state: lifecycle,
        cancellation: sender.cancellation.child(),
        follow_up: Arc::new(AddedText::new_subagent_message()),
        steer_tx: None,
        meta,
        outcome: Some(acpc_protocol::orchestration::SubagentOutcome {
            handle: record.handle.clone(),
            label: record.worker_name.clone(),
            candidate,
            moved_from: None,
            status,
            report: record.last_summary.unwrap_or_default(),
            elapsed_ms,
            failure_kind,
            retry_at_ms: None,
            resumable,
            resume_instruction,
        }),
        outcome_consumed: false,
        reviews: Default::default(),
        open_reviews: Default::default(),
    }
}

struct RootTurnRequest<'a> {
    lead: &'a mut Session,
    first: &'a str,
    root_scope: &'a str,
    generation: uuid::Uuid,
    control: &'a SubagentControl,
    sender: &'a ProjectionSender,
    fallback_enabled: bool,
    added_text: &'a AddedText,
    steering: Option<&'a mut PromptSteering>,
}

async fn run_root_turn(request: RootTurnRequest<'_>) -> anyhow::Result<()> {
    let RootTurnRequest {
        lead,
        first,
        root_scope,
        generation,
        control,
        sender,
        fallback_enabled,
        added_text,
        steering,
    } = request;
    let mut steering = steering;
    let meta = ProjectionMeta::root(root_scope);
    let mut prompt = first.to_owned();
    let mut join_progress = JoinProgress::default();
    let mut unreadable = UnreadableDelegations::default();
    let mut relief = LeadContextRelief::new(root_scope, sender);
    loop {
        ensure!(
            !sender.cancellation.is_cancelled(),
            "orchestration turn cancelled"
        );
        let secrets = vec![control.token().to_owned(), control.endpoint().location];
        added_text.taken_text_is_sent().await;
        let answer = Box::pin(collect_answer(
            crate::orchestration::answer::AnswerCollection {
                session: &mut *lead,
                prompt: &prompt,
                scope: root_scope,
                sender,
                cancellation: sender.cancellation.child_token(),
                meta: &meta,
                secrets,
                fallback_enabled,
                review_router: None,
                steering: steering.as_deref_mut(),
                research: None,
            },
        ))
        .await?;
        if fallback_enabled {
            match unreadable.answer_to(parse_fallback(&answer.text)) {
                FallbackDirective::Error(error) => {
                    prompt = error_prompt(&error)?;
                    relief.before_next_prompt(lead).await?;
                    continue;
                }
                FallbackDirective::Delegate(actions) => {
                    let results = execute_fallback_actions(control, actions).await;
                    prompt = results_prompt(&results)?;
                    relief.before_next_prompt(lead).await?;
                    continue;
                }
                FallbackDirective::None => {}
            }
        }
        if let Some(join) = Box::pin(continuation_prompt_with_steering(ContinuationContext {
            control,
            scope: root_scope,
            generation,
            progress: &mut join_progress,
            cancellation: &sender.cancellation,
            turn: None,
            steering: steering.as_deref_mut(),
        }))
        .await?
        {
            prompt = join;
            relief.before_next_prompt(lead).await?;
            continue;
        }
        if let Some(text) = added_text.take_or_close().await {
            prompt = text;
            relief.before_next_prompt(lead).await?;
            continue;
        }
        if fallback_enabled {
            answer.into_non_empty_text()?;
        }
        return Ok(());
    }
}

async fn execute_fallback_actions(
    control: &SubagentControl,
    actions: Vec<WorkerInvocation>,
) -> Vec<(String, String, bool)> {
    crate::orchestration::operations::invoke_batch(control.shared(), actions).await
}
