use std::fmt::Display;

use acpc_core::tier_preferences::remembered_candidate;
use acpc_core::{
    ConcurrencyLimit, LocalEventStore, LocalSettings, Registry, TierCandidate, TierMode,
};
use acpc_protocol::orchestration::Tier;
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::{FusionCommand, SetFusionArguments};
use crate::cli::terminal_output::write_stdout_line;
use crate::strings::cli;

use super::session_tiers::{check_candidates, parse_delegation_policy};

pub(super) async fn run_fusion(
    store: &LocalEventStore,
    action: FusionCommand,
) -> anyhow::Result<()> {
    match action {
        FusionCommand::Show => show_fusion(store).await,
        FusionCommand::Set(arguments) => set_fusion(store, *arguments).await,
    }
}

async fn show_fusion(store: &LocalEventStore) -> anyhow::Result<()> {
    write_settings(&store.load_settings().await?)?;
    Ok(())
}

fn write_settings(settings: &LocalSettings) -> std::io::Result<()> {
    let lead = settings
        .lead_harness
        .as_deref()
        .map(|harness_id| TierCandidate::new(harness_id).with_model(settings.lead_model.clone()));
    write_field(cli::FUSION_FIELD_MODE, settings.tier_mode.label())?;
    write_candidates(cli::FUSION_FIELD_LEAD, lead.as_slice())?;
    if settings.tier_mode == TierMode::ThreeTier {
        write_candidates(cli::FUSION_FIELD_MIDDLE, &settings.middle_candidates)?;
    }
    if settings.tier_mode != TierMode::Solo {
        write_candidates(cli::FUSION_FIELD_WORKER, &settings.worker_candidates)?;
        write_limits(&settings.concurrency_limits)?;
        write_delegation(settings)?;
    }
    Ok(())
}

fn write_field(name: &str, value: impl Display) -> std::io::Result<()> {
    let name = format!("{}:", t!(name));
    write_stdout_line(format!("{name:<19}{value}"))
}

fn write_candidates(name: &str, candidates: &[TierCandidate]) -> std::io::Result<()> {
    let several = candidates.len() > 1;
    if candidates.is_empty() {
        return write_field(name, "-");
    }
    candidates.iter().try_for_each(|candidate| {
        let mut shown = composition(candidate);
        if several {
            shown.push_str(&t!(
                cli::FUSION_CANDIDATE_INTELLIGENCE,
                intelligence = candidate.intelligence
            ));
        }
        write_field(name, shown)
    })
}

fn composition(candidate: &TierCandidate) -> String {
    let default_model = t!(cli::FUSION_DEFAULT_MODEL_LABEL);
    let model = candidate.model_id.as_deref().unwrap_or(&default_model);
    let details = match &candidate.effort {
        Some(effort) => t!(
            cli::FUSION_MODEL_WITH_EFFORT,
            model = model,
            effort = effort
        )
        .into_owned(),
        None => model.to_owned(),
    };
    format!("{} ({details})", candidate.harness_id)
}

fn write_limits(limits: &[ConcurrencyLimit]) -> std::io::Result<()> {
    limits.iter().try_for_each(|limit| {
        let agents = TierCandidate::new(limit.harness_id.clone())
            .with_model(limit.model_id.clone())
            .name();
        let value = t!(
            cli::FUSION_LIMIT,
            agents = agents,
            max = limit.max_concurrent
        );
        write_field(cli::FUSION_FIELD_LIMIT, value)
    })
}

fn write_delegation(settings: &LocalSettings) -> std::io::Result<()> {
    let workers = if settings.allow_automated_workers {
        t!(cli::FUSION_WORKERS_AUTHORIZED)
    } else {
        t!(cli::FUSION_WORKERS_NOT_AUTHORIZED)
    };
    let brief = if settings.delegation_include_session_brief {
        t!(cli::FUSION_SESSION_BRIEF_ENABLED)
    } else {
        t!(cli::FUSION_SESSION_BRIEF_DISABLED)
    };
    let timeout = t!(
        cli::FUSION_TASK_TIMEOUT,
        seconds = settings.delegation_timeout_secs
    );
    write_field(
        cli::FUSION_FIELD_DELEGATION,
        settings.delegation_policy.label(),
    )?;
    write_field(cli::FUSION_FIELD_TASK_TIMEOUT, timeout)?;
    write_field(cli::FUSION_FIELD_AUTOMATED_WORKERS, workers)?;
    write_field(cli::FUSION_FIELD_SESSION_BRIEF, brief)
}

async fn set_fusion(store: &LocalEventStore, arguments: SetFusionArguments) -> anyhow::Result<()> {
    let registry = store.load_registry().await?;
    let current = store.load_settings().await?;
    let middle_candidates = chosen_candidates(
        store,
        &registry,
        Tier::Middle,
        &current.middle_candidates,
        CandidateChoice {
            harness_id: arguments.middle.as_deref(),
            model: arguments.middle_model.as_deref(),
            listed: &arguments.middle_candidate,
        },
    )
    .await?;
    let worker_candidates = chosen_candidates(
        store,
        &registry,
        Tier::Worker,
        &current.worker_candidates,
        CandidateChoice {
            harness_id: arguments.worker.as_deref(),
            model: arguments.worker_model.as_deref(),
            listed: &arguments.worker_candidate,
        },
    )
    .await?;
    let lead = chosen_lead(store, &registry, &current, &arguments).await?;
    for limit in &arguments.limit {
        registry.harness(&limit.harness_id)?;
    }
    let settings = store
        .update_settings(move |settings| {
            if let Some(mode) = &arguments.mode {
                settings.tier_mode = TierMode::parse(mode).ok_or_else(|| {
                    anyhow!(t!(cli::FUSION_INVALID_MODE, mode = mode).to_string())
                })?;
            }
            if let Some(lead) = lead {
                settings.lead_harness = Some(lead.harness_id);
                settings.lead_model = lead.model_id;
            }
            if let Some(candidates) = middle_candidates {
                settings.middle_candidates = candidates;
            }
            if let Some(candidates) = worker_candidates {
                settings.worker_candidates = candidates;
            }
            assign_delegation(settings, &arguments)?;
            for limit in arguments.limit {
                limit.apply(&mut settings.concurrency_limits);
            }
            Ok(())
        })
        .await?;
    write_settings(&settings)?;
    if settings.tier_mode != TierMode::Solo && !settings.allow_automated_workers {
        write_stdout_line(t!(cli::FUSION_WORKERS_STAY_OFF))?;
    }
    Ok(())
}

async fn chosen_lead(
    store: &LocalEventStore,
    registry: &Registry,
    current: &LocalSettings,
    arguments: &SetFusionArguments,
) -> anyhow::Result<Option<TierCandidate>> {
    let model = arguments.lead_model.as_deref().map(non_empty);
    let harness_id = match (arguments.lead.as_deref(), &model) {
        (Some(harness_id), _) => harness_id,
        (None, None) => return Ok(None),
        (None, Some(_)) => current
            .effective_lead(registry)
            .ok_or_else(|| anyhow!(t!(cli::NO_HARNESS_CONFIGURED).to_string()))?,
    };
    registry.harness(harness_id)?;
    let lead = TierCandidate::new(harness_id);
    Ok(Some(match model {
        Some(model) => lead.with_model(model),
        None if current.lead_harness.as_deref() == Some(harness_id) => {
            lead.with_model(current.lead_model.clone())
        }
        None => remembered_candidate(store, Tier::Lead, harness_id, None).await,
    }))
}

struct CandidateChoice<'a> {
    harness_id: Option<&'a str>,
    model: Option<&'a str>,
    listed: &'a [TierCandidate],
}

async fn chosen_candidates(
    store: &LocalEventStore,
    registry: &Registry,
    tier: Tier,
    current: &[TierCandidate],
    choice: CandidateChoice<'_>,
) -> anyhow::Result<Option<Vec<TierCandidate>>> {
    let CandidateChoice {
        harness_id,
        model,
        listed,
    } = choice;
    if !listed.is_empty() {
        check_candidates(registry, listed)?;
        return Ok(Some(listed.to_vec()));
    }
    if harness_id.is_none() && model.is_none() {
        return Ok(None);
    }
    let sole = match current {
        [sole] => Some(sole),
        _ => None,
    };
    let harness_id = match (harness_id, sole) {
        (Some(harness_id), _) => harness_id,
        (None, Some(sole)) => sole.harness_id.as_str(),
        (None, None) => bail!(
            t!(
                cli::FUSION_MODEL_NEEDS_ONE_CANDIDATE,
                tier = tier.label(),
                count = current.len()
            )
            .to_string()
        ),
    };
    registry.harness(harness_id)?;
    let unchanged = sole.filter(|sole| sole.harness_id == harness_id);
    let candidate = match (model.map(non_empty), unchanged) {
        (None, Some(sole)) => sole.clone(),
        (None, None) => remembered_candidate(store, tier, harness_id, None).await,
        (Some(None), _) => TierCandidate::new(harness_id),
        (Some(model_id), _) => remembered_candidate(store, tier, harness_id, model_id).await,
    };
    let intelligence = unchanged.map_or(candidate.intelligence, |sole| sole.intelligence);
    Ok(Some(vec![TierCandidate {
        intelligence,
        ..candidate
    }]))
}

fn assign_delegation(
    settings: &mut LocalSettings,
    arguments: &SetFusionArguments,
) -> anyhow::Result<()> {
    if let Some(allow) = arguments.allow_automated_workers {
        settings.allow_automated_workers = allow;
    }
    if let Some(value) = &arguments.delegation_policy {
        settings.delegation_policy = parse_delegation_policy(value)?;
    }
    if let Some(value) = arguments.delegation_timeout_secs {
        settings.delegation_timeout_secs = value;
    }
    if let Some(include) = arguments.include_session_brief {
        settings.delegation_include_session_brief = include;
    }
    Ok(())
}

pub(super) fn non_empty(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "default" || trimmed == "none" {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
