use acpc_core::approvals::{DecisionBroker, HeadlessPosture};
use acpc_core::orchestration::consumer_subscription_warning;
use acpc_core::research::{
    ResearchCommand, ResearchEnd, ResearchTurn, research_delegation, run_research,
};
use acpc_core::{LocalEventStore, Session, TierCandidate};
use acpc_protocol::events::Event;
use acpc_protocol::orchestration::ResearchEndReason;
use rust_i18n::t;
use tokio_util::sync::CancellationToken;
use uuid::Uuid;

use super::display::ResearchDisplay;
use crate::cli::terminal_output::{write_answer_text, write_stderr_line};
use crate::orchestration_output::{announce_posture, enter_manual_mode, spawn_posture_supervisor};
use crate::strings::research as strings;
use crate::terminal_session::TerminalSessionContext;
use crate::terminal_text::visible_text;

pub(crate) async fn run_oneshot_research(
    session: &mut Session,
    store: &LocalEventStore,
    logical_session_id: Uuid,
    command: ResearchCommand,
    context: &TerminalSessionContext,
) -> anyhow::Result<()> {
    let ResearchCommand::Start { request, question } = command else {
        anyhow::bail!(t!(strings::USAGE).into_owned());
    };
    let registry = store.load_registry().await?;
    let lead = lead_of(session, &context.current_harness);
    let delegation = research_delegation(&lead, context.orchestration.as_ref());
    let posture = &context.headless_posture;
    announce_posture(posture);
    if let Some(warning) = consumer_subscription_warning(&registry, &delegation) {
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
            delegation,
            broker: Some(broker),
            approval_mode: None,
            cancellation,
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
    let recorded = store
        .append(logical_session_id, turn_end(turn_id, &result))
        .await;
    let end = result?;
    recorded?;
    show_result(end, posture)
}

fn lead_of(session: &Session, harness_id: &str) -> TierCandidate {
    let controls = session.controls();
    let effort = controls
        .thought_level_option()
        .and_then(|option| option.current_value_str())
        .map(str::to_owned);
    TierCandidate {
        model_id: controls.current_model.clone(),
        effort,
        ..TierCandidate::new(harness_id.to_owned())
    }
}

fn turn_end(turn_id: Uuid, result: &anyhow::Result<ResearchEnd>) -> Event {
    match result {
        Ok(end) => match end.reason {
            ResearchEndReason::Completed
            | ResearchEndReason::TimeLimit
            | ResearchEndReason::NoWebAccess => Event::PromptFinished {
                turn_id: Some(turn_id),
            },
            ResearchEndReason::Stopped => Event::PromptCancelled { turn_id },
            ResearchEndReason::Failed => Event::PromptFailed {
                turn_id: Some(turn_id),
                reason: end.message.clone(),
            },
        },
        Err(error) => Event::PromptFailed {
            turn_id: Some(turn_id),
            reason: Some(error.to_string()),
        },
    }
}

fn show_result(end: ResearchEnd, posture: &HeadlessPosture) -> anyhow::Result<()> {
    if let Some(report) = end.report {
        return Ok(write_answer_text(&visible_text(&format!("{report}\n")))?);
    }
    let reason = match end.reason {
        ResearchEndReason::Stopped => t!(strings::STOPPED).into_owned(),
        ResearchEndReason::TimeLimit => t!(strings::TIME_LIMIT).into_owned(),
        ResearchEndReason::Completed
        | ResearchEndReason::NoWebAccess
        | ResearchEndReason::Failed => end.message.unwrap_or_default(),
    };
    let web_not_allowed =
        !posture.allow_web && !posture.allow_all && end.reason != ResearchEndReason::Failed;
    let reason = if web_not_allowed {
        t!(strings::WEB_NOT_ALLOWED, reason = reason).into_owned()
    } else {
        reason
    };
    anyhow::bail!(visible_text(&reason))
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
