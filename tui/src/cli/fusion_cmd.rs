use acpc_core::tier_preferences::remembered_candidate;
use acpc_core::{LocalEventStore, LocalSettings, Registry, TierCandidate, TierMode};
use acpc_protocol::orchestration::Tier;
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::{FusionCommand, SetFusionArguments};
use crate::cli::terminal_output::write_stdout_line;
use crate::strings::cli;

pub(super) async fn run_fusion(
    store: &LocalEventStore,
    action: FusionCommand,
) -> anyhow::Result<()> {
    match action {
        FusionCommand::Show => show_fusion(store).await,
        FusionCommand::Set(arguments) => set_fusion(store, arguments).await,
    }
}

async fn show_fusion(store: &LocalEventStore) -> anyhow::Result<()> {
    let settings = store.load_settings().await?;
    let default_model = t!(cli::FUSION_DEFAULT_MODEL_LABEL);
    write_stdout_line(t!(cli::FUSION_MODE_LINE, mode = settings.tier_mode.label()))?;
    write_stdout_line(t!(
        cli::FUSION_LEAD_LINE,
        harness = settings.lead_harness.as_deref().unwrap_or("-"),
        model = settings
            .lead_model
            .as_deref()
            .unwrap_or(default_model.as_ref())
    ))?;
    if settings.tier_mode == TierMode::ThreeTier {
        show_candidates(cli::FUSION_MIDDLE_LINE, &settings.middle_candidates)?;
    }
    if settings.tier_mode != TierMode::Solo {
        show_worker_delegation(&settings)?;
    }
    Ok(())
}

fn show_candidates(line: &str, candidates: &[TierCandidate]) -> std::io::Result<()> {
    let default_model = t!(cli::FUSION_DEFAULT_MODEL_LABEL);
    if candidates.is_empty() {
        return write_stdout_line(t!(line, harness = "-", model = default_model));
    }
    candidates.iter().try_for_each(|candidate| {
        write_stdout_line(t!(
            line,
            harness = candidate.harness_id,
            model = candidate
                .model_id
                .as_deref()
                .unwrap_or(default_model.as_ref())
        ))
    })
}

fn show_worker_delegation(settings: &LocalSettings) -> std::io::Result<()> {
    show_candidates(cli::FUSION_WORKER_LINE, &settings.worker_candidates)?;
    write_stdout_line(t!(
        cli::FUSION_DELEGATION_LINE,
        policy = settings.delegation_policy.as_str()
    ))?;
    write_stdout_line(t!(
        cli::FUSION_DELEGATION_TIMEOUT_LINE,
        seconds = settings.delegation_timeout_secs
    ))?;
    let workers_state = if settings.allow_automated_workers {
        t!(cli::FUSION_WORKERS_AUTHORIZED)
    } else {
        t!(cli::FUSION_WORKERS_NOT_AUTHORIZED)
    };
    write_stdout_line(t!(cli::FUSION_WORKERS_LINE, state = workers_state.as_ref()))?;
    let brief_state = if settings.delegation_include_session_brief {
        t!(cli::FUSION_SESSION_BRIEF_ENABLED)
    } else {
        t!(cli::FUSION_SESSION_BRIEF_DISABLED)
    };
    write_stdout_line(t!(
        cli::FUSION_SESSION_BRIEF_LINE,
        state = brief_state.as_ref()
    ))
}

async fn set_fusion(store: &LocalEventStore, arguments: SetFusionArguments) -> anyhow::Result<()> {
    let registry = store.load_registry().await?;
    let current = store.load_settings().await?;
    let middle_candidates = chosen_candidates(
        store,
        &registry,
        Tier::Middle,
        current.middle_candidates,
        (
            arguments.middle.as_deref(),
            arguments.middle_model.as_deref(),
        ),
    )
    .await?;
    let worker_candidates = chosen_candidates(
        store,
        &registry,
        Tier::Worker,
        current.worker_candidates,
        (
            arguments.worker.as_deref(),
            arguments.worker_model.as_deref(),
        ),
    )
    .await?;
    let settings = store
        .update_settings(move |settings| {
            if let Some(mode) = &arguments.mode {
                settings.tier_mode = TierMode::parse(mode).ok_or_else(|| {
                    anyhow!(t!(cli::FUSION_INVALID_MODE, mode = mode).to_string())
                })?;
            }
            assign_harness(
                &registry,
                &mut settings.lead_harness,
                arguments.lead.as_deref(),
            )?;
            assign_model(&mut settings.lead_model, arguments.lead_model.as_deref());
            settings.middle_candidates = middle_candidates;
            settings.worker_candidates = worker_candidates;
            assign_delegation(settings, &arguments)
        })
        .await?;
    write_stdout_line(t!(cli::FUSION_SAVED, mode = settings.tier_mode.label()))?;
    Ok(())
}

async fn chosen_candidates(
    store: &LocalEventStore,
    registry: &Registry,
    tier: Tier,
    current: Vec<TierCandidate>,
    (harness_id, model): (Option<&str>, Option<&str>),
) -> anyhow::Result<Vec<TierCandidate>> {
    if harness_id.is_none() && model.is_none() {
        return Ok(current);
    }
    let sole = match current.as_slice() {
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
    let intelligence_rank =
        unchanged.map_or(candidate.intelligence_rank, |sole| sole.intelligence_rank);
    Ok(vec![TierCandidate {
        intelligence_rank,
        ..candidate
    }])
}

fn assign_harness(
    registry: &Registry,
    setting: &mut Option<String>,
    harness_id: Option<&str>,
) -> anyhow::Result<()> {
    if let Some(id) = harness_id {
        registry.harness(id)?;
        *setting = Some(id.to_owned());
    }
    Ok(())
}

fn assign_model(setting: &mut Option<String>, model: Option<&str>) {
    if let Some(model) = model {
        *setting = non_empty(model);
    }
}

fn assign_delegation(
    settings: &mut LocalSettings,
    arguments: &SetFusionArguments,
) -> anyhow::Result<()> {
    if let Some(allow) = arguments.allow_automated_workers {
        settings.allow_automated_workers = allow;
    }
    if let Some(value) = &arguments.delegation_policy {
        settings.delegation_policy =
            acpc_core::DelegationPolicy::parse(value).ok_or_else(|| {
                anyhow!(t!(cli::INVALID_DELEGATION_POLICY, value = value).to_string())
            })?;
    }
    if let Some(value) = arguments.delegation_timeout_secs {
        if !(1..=acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS).contains(&value) {
            bail!(t!(cli::INVALID_DELEGATION_TIMEOUT, value = value).to_string());
        }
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
