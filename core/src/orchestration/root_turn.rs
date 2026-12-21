use anyhow::ensure;

use crate::orchestration::answer::{collect_answer, redact_text};
use crate::orchestration::control::{RuntimeOrchestration, SubagentControl, WorkerInvocation};
use crate::orchestration::fallback::{
    FallbackDirective, error_prompt, parse_fallback, results_prompt,
};
use crate::orchestration::join::{JoinProgress, continuation_prompt};
use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::projection::{ProjectionMeta, ProjectionSender};
use crate::session::{PromptSteering, Session};

const MAX_FALLBACK_ROUNDS: usize = 12;

pub(super) struct PreparedRoot {
    pub control: SubagentControl,
    pub runtime: RuntimeOrchestration,
    pub prompt: String,
    pub fallback_enabled: bool,
    pub bootstrap_attempt: bool,
}

pub(super) async fn run_root(
    lead: &mut Session,
    prepared: PreparedRoot,
    root_scope: &str,
    sender: ProjectionSender,
    steering: Option<&mut PromptSteering>,
) -> anyhow::Result<()> {
    let generation = prepared
        .control
        .activate(
            prepared.runtime,
            root_scope.to_owned(),
            OrchestrationTier::Lead,
            sender.clone(),
        )
        .await;
    let result = run_root_turn(
        lead,
        &prepared.prompt,
        root_scope,
        generation,
        &prepared.control,
        &sender,
        prepared.fallback_enabled,
        steering,
    )
    .await;
    prepared.control.deactivate().await;
    if result.is_err() {
        prepared.control.shutdown_children().await;
    }
    result.map_err(|error| {
        let secrets = vec![
            prepared.control.token().to_owned(),
            prepared.control.endpoint().location.clone(),
        ];
        anyhow::anyhow!(redact_text(&format!("{error:#}"), &secrets))
    })
}

#[allow(clippy::too_many_arguments)]
async fn run_root_turn(
    lead: &mut Session,
    first: &str,
    root_scope: &str,
    generation: uuid::Uuid,
    control: &SubagentControl,
    sender: &ProjectionSender,
    fallback_enabled: bool,
    mut steering: Option<&mut PromptSteering>,
) -> anyhow::Result<()> {
    let meta = ProjectionMeta::root(root_scope);
    let mut prompt = first.to_owned();
    let mut join_progress = JoinProgress::default();
    let mut round = 0usize;
    loop {
        ensure!(
            !sender.cancellation.is_cancelled(),
            "orchestration turn cancelled"
        );
        let secrets = vec![
            control.token().to_owned(),
            control.endpoint().location.clone(),
        ];
        let answer = collect_answer(
            lead,
            &prompt,
            root_scope,
            sender,
            &meta,
            secrets,
            fallback_enabled,
            fallback_enabled,
            None,
            steering.as_deref_mut(),
        )
        .await?;
        if fallback_enabled {
            match parse_fallback(&answer) {
                FallbackDirective::Error(error) => {
                    round += 1;
                    ensure!(
                        round <= MAX_FALLBACK_ROUNDS,
                        "orchestration fallback round limit"
                    );
                    prompt = error_prompt(&error);
                    continue;
                }
                FallbackDirective::Delegate(actions) => {
                    let all_awaits = actions
                        .iter()
                        .all(|action| matches!(action, WorkerInvocation::Await { .. }));
                    let results = execute_fallback_actions(control, actions).await;
                    if !crate::orchestration::operations::timeout_only_results(all_awaits, &results)
                    {
                        round += 1;
                        ensure!(
                            round <= MAX_FALLBACK_ROUNDS,
                            "orchestration fallback round limit"
                        );
                    }
                    prompt = results_prompt(&results)?;
                    continue;
                }
                FallbackDirective::None => {}
            }
        }
        if let Some(join) = continuation_prompt(
            control,
            root_scope,
            generation,
            &mut join_progress,
            &sender.cancellation,
            fallback_enabled,
        )
        .await?
        {
            round += 1;
            ensure!(
                round <= MAX_FALLBACK_ROUNDS,
                "orchestration fallback round limit"
            );
            prompt = join;
            continue;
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
