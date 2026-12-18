use anyhow::ensure;

use crate::orchestration::answer::{collect_answer, redact_text};
use crate::orchestration::control::{RuntimeOrchestration, SubagentControl, WorkerInvocation};
use crate::orchestration::fallback::{
    FallbackDirective, error_prompt, parse_fallback, results_prompt,
};
use crate::orchestration::policy::OrchestrationTier;
use crate::orchestration::projection::{ProjectionMeta, ProjectionSender};
use crate::session::Session;

const MAX_FALLBACK_ROUNDS: usize = 8;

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
) -> anyhow::Result<()> {
    prepared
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
        &prepared.control,
        &sender,
        prepared.fallback_enabled,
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

async fn run_root_turn(
    lead: &mut Session,
    first: &str,
    root_scope: &str,
    control: &SubagentControl,
    sender: &ProjectionSender,
    fallback_enabled: bool,
) -> anyhow::Result<()> {
    let meta = ProjectionMeta::root(root_scope);
    let mut prompt = first.to_owned();
    for round in 0..=MAX_FALLBACK_ROUNDS {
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
        )
        .await?;
        if !fallback_enabled {
            return Ok(());
        }
        match parse_fallback(&answer) {
            FallbackDirective::None => return Ok(()),
            FallbackDirective::Error(error) => {
                ensure!(
                    round < MAX_FALLBACK_ROUNDS,
                    "orchestration fallback round limit"
                );
                prompt = error_prompt(&error);
            }
            FallbackDirective::Delegate(actions) => {
                ensure!(
                    round < MAX_FALLBACK_ROUNDS,
                    "orchestration fallback round limit"
                );
                let results = execute_fallback_actions(control, actions).await;
                prompt = results_prompt(&results)?;
            }
        }
    }
    Err(anyhow::anyhow!("orchestration fallback round limit"))
}

async fn execute_fallback_actions(
    control: &SubagentControl,
    actions: Vec<WorkerInvocation>,
) -> Vec<(String, String, bool)> {
    crate::orchestration::operations::invoke_batch(control.shared(), actions).await
}
