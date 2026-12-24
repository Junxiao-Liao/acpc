use acpc_core::{LocalEventStore, LocalSettings, Registry, TierMode};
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
        write_stdout_line(t!(
            cli::FUSION_MIDDLE_LINE,
            harness = settings.middle_harness.as_deref().unwrap_or("-"),
            model = settings
                .middle_model
                .as_deref()
                .unwrap_or(default_model.as_ref())
        ))?;
    }
    if settings.tier_mode != TierMode::Solo {
        show_worker_delegation(&settings, &default_model)?;
    }
    Ok(())
}

fn show_worker_delegation(settings: &LocalSettings, default_model: &str) -> std::io::Result<()> {
    write_stdout_line(t!(
        cli::FUSION_WORKER_LINE,
        harness = settings.worker_harness.as_deref().unwrap_or("-"),
        model = settings.worker_model.as_deref().unwrap_or(default_model)
    ))?;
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
    let mut settings = store.load_settings().await?;
    if let Some(mode) = &arguments.mode {
        settings.tier_mode = TierMode::parse(mode)
            .ok_or_else(|| anyhow!(t!(cli::FUSION_INVALID_MODE, mode = mode).to_string()))?;
    }
    assign_tiers(&registry, &mut settings, &arguments)?;
    assign_delegation(&mut settings, &arguments)?;
    store.save_settings(&settings).await?;
    write_stdout_line(t!(cli::FUSION_SAVED, mode = settings.tier_mode.label()))?;
    Ok(())
}

fn assign_tiers(
    registry: &Registry,
    settings: &mut LocalSettings,
    arguments: &SetFusionArguments,
) -> anyhow::Result<()> {
    assign_harness(
        registry,
        &mut settings.lead_harness,
        arguments.lead.as_deref(),
    )?;
    assign_model(&mut settings.lead_model, arguments.lead_model.as_deref());
    assign_harness(
        registry,
        &mut settings.middle_harness,
        arguments.middle.as_deref(),
    )?;
    assign_model(
        &mut settings.middle_model,
        arguments.middle_model.as_deref(),
    );
    assign_harness(
        registry,
        &mut settings.worker_harness,
        arguments.worker.as_deref(),
    )?;
    assign_model(
        &mut settings.worker_model,
        arguments.worker_model.as_deref(),
    );
    Ok(())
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
