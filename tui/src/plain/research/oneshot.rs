use acpc_core::approvals::{DecisionBroker, HeadlessPosture};
use acpc_core::orchestration::consumer_subscription_warning;
use acpc_core::research::{
    ResearchCommand, ResearchEnd, ResearchTurn, agents_beside_lead, research_lead, run_research,
    turn_outcome,
};
use acpc_core::{LocalEventStore, Session};
use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchEndReason;
use rust_i18n::t;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::display::{ResearchDisplay, shown_report};
use crate::cli::terminal_output::write_stderr_line;
use crate::orchestration_output::{announce_posture, enter_manual_mode, spawn_posture_supervisor};
use crate::strings::research as strings;
use crate::terminal_session::TerminalSessionContext;

pub(crate) async fn run_oneshot_research(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    command: ResearchCommand,
    context: &TerminalSessionContext,
) -> anyhow::Result<()> {
    let Some((request, question)) = command.request(store, logical_session_id).await? else {
        anyhow::bail!(t!(strings::USAGE).into_owned());
    };
    let registry = store.load_registry().await?;
    let lead = research_lead(session, &context.current_harness);
    let beside_lead = agents_beside_lead(&lead, context.orchestration.as_ref());
    let posture = &context.headless_posture;
    announce_posture(posture);
    if let Some(warning) = consumer_subscription_warning(&registry, &beside_lead) {
        write_stderr_line(warning);
    }
    enter_manual_mode(session).await?;
    let broker =
        DecisionBroker::new(store.clone(), logical_session_id).with_posture(posture.clone());
    let cancellation = CancellationToken::new();
    let _posture_supervisor = spawn_posture_supervisor(&broker, cancellation.clone());
    tokio::spawn(stop_when_interrupted(cancellation.clone()));
    let turn_id = Uuid::new_v4();
    store
        .append(
            logical_session_id,
            Event::PromptSubmitted {
                text: question.clone(),
                turn_id: Some(turn_id),
                source_turn_id: None,
                steered: false,
                research: Some(request.clone()),
            },
        )
        .await?;
    let mut display = ResearchDisplay::default();
    let result = Box::pin(run_research(
        ResearchTurn {
            registry: &registry,
            store,
            local_cwd: &context.local_cwd,
            logical_session_id,
            turn_id,
            request: &request,
            question: &question,
            lead,
            tiers: context.orchestration.clone(),
            elsewhere: None,
            broker: Some(broker),
            cancellation: cancellation.into(),
            queue: None,
        },
        async |event| -> anyhow::Result<()> {
            display
                .lines(&event)
                .into_iter()
                .for_each(write_stderr_line);
            store.append(logical_session_id, event).await?;
            Ok(())
        },
    ))
    .await;
    let _limit = store.give_up_waiting_soon();
    let (outcome, reason) = turn_outcome(&result);
    let recorded = store
        .append(logical_session_id, outcome.event(turn_id, reason))
        .await;
    let end = result?;
    recorded?;
    show_result(end, posture)
}

fn show_result(end: ResearchEnd, posture: &HeadlessPosture) -> anyhow::Result<()> {
    let web_not_allowed =
        !posture.allow_web && !posture.allow_all && end.reason != ResearchEndReason::Failed;
    let reason = match shown_report(end)? {
        Some(reason) if web_not_allowed => {
            t!(strings::WEB_NOT_ALLOWED, reason = reason).into_owned()
        }
        Some(reason) => reason,
        None => return Ok(()),
    };
    anyhow::bail!(reason)
}

async fn stop_when_interrupted(cancellation: CancellationToken) {
    if tokio::signal::ctrl_c().await.is_ok() {
        tokio::join!(quit_when_interrupted_again(), async {
            write_stderr_line(t!(strings::STOPPING));
            cancellation.cancel();
        });
    }
}

async fn quit_when_interrupted_again() {
    if tokio::signal::ctrl_c().await.is_ok() {
        exit_after_interrupt();
    }
}

#[expect(
    clippy::exit,
    reason = "a second Ctrl+C must end the program at once with the shell's SIGINT status"
)]
fn exit_after_interrupt() -> ! {
    std::process::exit(130)
}
