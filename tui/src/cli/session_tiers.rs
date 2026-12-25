use acpc_core::registry::validate_tier_candidates;
use acpc_core::tier_preferences::remembered_candidate;
use acpc_core::{ActiveOrchestration, DelegationPolicy, LocalEventStore, Registry, TierCandidate};
use acpc_protocol::orchestration::Tier;
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::SessionTierArguments;
use crate::strings::cli;

pub(crate) async fn session_orchestration(
    store: &LocalEventStore,
    arguments: SessionTierArguments,
) -> anyhow::Result<Option<ActiveOrchestration>> {
    let worker = named_or_listed(
        store,
        Tier::Worker,
        (arguments.worker, arguments.worker_model),
        arguments.worker_candidate,
    )
    .await;
    if worker.is_empty() {
        return Ok(None);
    }
    if !arguments.allow_automated_workers {
        bail!(t!(cli::AUTOMATED_WORKERS_REQUIRE_FLAG).to_string());
    }
    let middle = named_or_listed(
        store,
        Tier::Middle,
        (arguments.middle, arguments.middle_model),
        arguments.middle_candidate,
    )
    .await;
    let registry = store.load_registry().await?;
    check_candidates(&registry, &middle)?;
    check_candidates(&registry, &worker)?;
    let delegation_policy = arguments
        .delegation_policy
        .as_deref()
        .map(parse_delegation_policy)
        .transpose()?
        .unwrap_or_default();
    Ok(Some(ActiveOrchestration {
        middle,
        worker,
        delegation_policy,
    }))
}

async fn named_or_listed(
    store: &LocalEventStore,
    tier: Tier,
    (harness_id, model_id): (Option<String>, Option<String>),
    listed: Vec<TierCandidate>,
) -> Vec<TierCandidate> {
    match harness_id {
        Some(harness_id) => vec![remembered_candidate(store, tier, &harness_id, model_id).await],
        None => listed,
    }
}

pub(super) fn check_candidates(
    registry: &Registry,
    candidates: &[TierCandidate],
) -> anyhow::Result<()> {
    for candidate in candidates {
        registry.harness(&candidate.harness_id)?;
    }
    validate_tier_candidates(candidates)
}

pub(super) fn parse_delegation_policy(value: &str) -> anyhow::Result<DelegationPolicy> {
    DelegationPolicy::parse(value)
        .ok_or_else(|| anyhow!(t!(cli::INVALID_DELEGATION_POLICY, value = value).to_string()))
}
