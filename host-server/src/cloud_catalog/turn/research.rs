use std::path::Path;

use acpc_core::LocalEventStore;
use acpc_core::approvals::DecisionBroker;
use acpc_core::orchestration::DIRECTORY_ELSEWHERE;
use acpc_core::registry::{Registry, TierCandidate};
use acpc_core::research::{ResearchTurn, run_research, turn_outcome};
use acpc_core::turn_queue::TurnOutcome;
use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchRequest;

use tokio::sync::mpsc;

use super::execute::reason_of;
use super::{TurnEnd, TurnRequest};
use crate::ApiError;
use crate::cloud_catalog::chat_turns::live_turns::LiveTurn;
use crate::cloud_catalog::chat_turns::routing::EffectiveTarget;
use crate::cloud_catalog::store::unavailable;
use crate::hosted_runtime::{HostedRuntime, Target};

pub(super) struct Researched {
    pub events: Vec<Event>,
    pub end: TurnEnd,
}

pub(super) async fn research(
    request: &TurnRequest,
    asked: &ResearchRequest,
    live: &LiveTurn,
    runtime: &HostedRuntime,
    (target, choice): (&Target, &EffectiveTarget),
) -> Result<Researched, ApiError> {
    let store = notes_of_the_run(request, asked).await?;
    live.status("generating");
    let registry = Registry::default();
    let lead = TierCandidate {
        model_id: Some(choice.model.clone()),
        effort: choice.effort.clone(),
        ..TierCandidate::new(choice.harness.clone())
    };
    let turn = ResearchTurn {
        registry: &registry,
        store: &store,
        local_cwd: Path::new(DIRECTORY_ELSEWHERE),
        logical_session_id: request.chat,
        turn_id: request.turn_id,
        request: asked,
        question: &request.text,
        lead,
        tiers: None,
        broker: Some(DecisionBroker::new(store.clone(), request.chat)),
        cancellation: live.stop.token().into(),
        queue: None,
        elsewhere: Some(runtime.agents_of_the_research_in_turn(&choice.harness, target)),
    };
    let (happened, mut happening) = mpsc::unbounded_channel();
    let running = Box::pin(run_research(turn, async move |event| {
        happened.send(event)?;
        Ok(())
    }));
    let showing = async {
        let mut events = Vec::new();
        while let Some(event) = happening.recv().await {
            if is_part_of_the_research(&event) {
                live.show_research(&event);
                events.push(event);
            }
        }
        events
    };
    let (result, events) = tokio::join!(running, showing);
    let end = live.stop.end().unwrap_or_else(|| match &result {
        Err(error) => TurnEnd::Failed(reason_of(error)),
        Ok(_) => match turn_outcome(&result) {
            (TurnOutcome::Finished, _) => TurnEnd::Finished,
            (TurnOutcome::Cancelled, _) => TurnEnd::Cancelled,
            (TurnOutcome::Failed, reason) => TurnEnd::Failed(reason.unwrap_or_default()),
        },
    });
    Ok(Researched { events, end })
}

async fn notes_of_the_run(
    request: &TurnRequest,
    asked: &ResearchRequest,
) -> Result<LocalEventStore, ApiError> {
    let failed = |_| unavailable();
    let store = LocalEventStore::open_ephemeral().await.map_err(failed)?;
    store
        .create(request.chat, DIRECTORY_ELSEWHERE)
        .await
        .map_err(failed)?;
    if asked.continues.is_some() {
        for event in earlier_research(request).await? {
            store.append(request.chat, event).await.map_err(failed)?;
        }
    }
    Ok(store)
}

async fn earlier_research(request: &TurnRequest) -> Result<Vec<Event>, ApiError> {
    let TurnRequest {
        catalog,
        owner,
        chat,
        ..
    } = request;
    let mut found = Vec::new();
    let mut after = 0;
    loop {
        let page = catalog.replay(owner, *chat, after).await?;
        let Some(last) = page.last() else {
            return Ok(found);
        };
        after = last.seq;
        let events = page.into_iter().map(|recorded| recorded.event);
        found.extend(events.filter(|event| {
            matches!(event, Event::PromptSubmitted { .. }) || is_update_of_a_research(event)
        }));
    }
}

fn is_part_of_the_research(event: &Event) -> bool {
    matches!(event, Event::AgentUpdate { .. }) || is_update_of_a_research(event)
}

fn is_update_of_a_research(event: &Event) -> bool {
    matches!(event, Event::OrchestrationUpdate { update, .. }
        if update.get("sessionUpdate").is_some_and(|kind| kind == "research_update"))
}
