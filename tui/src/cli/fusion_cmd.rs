use acpc_core::{LocalEventStore, TierMode};
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::FusionCommand;
use crate::strings::cli;

pub(super) async fn run_fusion(
    store: &LocalEventStore,
    action: FusionCommand,
) -> anyhow::Result<()> {
    match action {
        FusionCommand::Show => {
            let settings = store.load_settings().await?;
            let default_model = t!(cli::FUSION_DEFAULT_MODEL_LABEL);
            println!(
                "{}",
                t!(cli::FUSION_MODE_LINE, mode = settings.tier_mode.label())
            );
            println!(
                "{}",
                t!(
                    cli::FUSION_LEAD_LINE,
                    harness = settings.lead_harness.as_deref().unwrap_or("-"),
                    model = settings
                        .lead_model
                        .as_deref()
                        .unwrap_or(default_model.as_ref())
                )
            );
            if settings.tier_mode == TierMode::ThreeTier {
                println!(
                    "{}",
                    t!(
                        cli::FUSION_MIDDLE_LINE,
                        harness = settings.middle_harness.as_deref().unwrap_or("-"),
                        model = settings
                            .middle_model
                            .as_deref()
                            .unwrap_or(default_model.as_ref())
                    )
                );
            }
            if settings.tier_mode != TierMode::Solo {
                println!(
                    "{}",
                    t!(
                        cli::FUSION_WORKER_LINE,
                        harness = settings.worker_harness.as_deref().unwrap_or("-"),
                        model = settings
                            .worker_model
                            .as_deref()
                            .unwrap_or(default_model.as_ref())
                    )
                );
                println!(
                    "{}",
                    t!(
                        cli::FUSION_DELEGATION_LINE,
                        policy = settings.delegation_policy.as_str()
                    )
                );
                println!(
                    "{}",
                    t!(
                        cli::FUSION_DELEGATION_TIMEOUT_LINE,
                        seconds = settings.delegation_timeout_secs
                    )
                );
                let workers_state = if settings.allow_automated_workers {
                    t!(cli::FUSION_WORKERS_AUTHORIZED)
                } else {
                    t!(cli::FUSION_WORKERS_NOT_AUTHORIZED)
                };
                println!(
                    "{}",
                    t!(cli::FUSION_WORKERS_LINE, state = workers_state.as_ref())
                );
                let brief_state = if settings.delegation_include_session_brief {
                    t!(cli::FUSION_SESSION_BRIEF_ENABLED)
                } else {
                    t!(cli::FUSION_SESSION_BRIEF_DISABLED)
                };
                println!(
                    "{}",
                    t!(cli::FUSION_SESSION_BRIEF_LINE, state = brief_state.as_ref())
                );
            }
            Ok(())
        }
        FusionCommand::Set {
            mode,
            lead,
            lead_model,
            middle,
            middle_model,
            worker,
            worker_model,
            allow_automated_workers,
            delegation_policy,
            delegation_timeout_secs,
            include_session_brief,
        } => {
            let registry = store.load_registry().await?;
            let mut settings = store.load_settings().await?;
            if let Some(mode_str) = mode {
                settings.tier_mode = TierMode::parse(&mode_str).ok_or_else(|| {
                    anyhow!(t!(cli::FUSION_INVALID_MODE, mode = mode_str).to_string())
                })?;
            }
            if let Some(id) = lead {
                registry.harness(&id)?;
                settings.lead_harness = Some(id);
            }
            if let Some(model) = lead_model {
                settings.lead_model = non_empty(model);
            }
            if let Some(id) = middle {
                registry.harness(&id)?;
                settings.middle_harness = Some(id);
            }
            if let Some(model) = middle_model {
                settings.middle_model = non_empty(model);
            }
            if let Some(id) = worker {
                registry.harness(&id)?;
                settings.worker_harness = Some(id);
            }
            if let Some(model) = worker_model {
                settings.worker_model = non_empty(model);
            }
            if let Some(allow) = allow_automated_workers {
                settings.allow_automated_workers = allow;
            }
            if let Some(value) = delegation_policy {
                settings.delegation_policy = acpc_core::DelegationPolicy::parse(&value)
                    .ok_or_else(|| {
                        anyhow!(t!(cli::INVALID_DELEGATION_POLICY, value = value).to_string())
                    })?;
            }
            if let Some(value) = delegation_timeout_secs {
                if !(1..=acpc_protocol::orchestration::DELEGATION_MAX_TIMEOUT_SECS).contains(&value)
                {
                    bail!(t!(cli::INVALID_DELEGATION_TIMEOUT, value = value).to_string());
                }
                settings.delegation_timeout_secs = value;
            }
            if let Some(include) = include_session_brief {
                settings.delegation_include_session_brief = include;
            }
            store.save_settings(&settings).await?;
            println!(
                "{}",
                t!(cli::FUSION_SAVED, mode = settings.tier_mode.label())
            );
            Ok(())
        }
    }
}

pub(super) fn non_empty(value: String) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() || trimmed == "default" || trimmed == "none" {
        None
    } else {
        Some(trimmed.to_owned())
    }
}
