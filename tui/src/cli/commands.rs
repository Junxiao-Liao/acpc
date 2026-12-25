use std::path::Path;

use acpc_core::{HandoffPolicy, LocalEventStore, LocalSettings, StorageSettings};
use anyhow::anyhow;
use rust_i18n::t;

use crate::arguments::{CliCommand, ConfigCommand, HistoryLimitArguments};
use crate::cli::terminal_output::write_stdout_line;
use crate::strings::cli;

pub(crate) async fn run(
    store: &LocalEventStore,
    command: CliCommand,
    cwd: Option<&Path>,
) -> anyhow::Result<()> {
    match command {
        CliCommand::Harness { action } => {
            Box::pin(super::harness_cmd::run_harness(store, action, cwd)).await
        }
        CliCommand::Fusion { action } => super::fusion_cmd::run_fusion(store, action).await,
        CliCommand::Config { action } => run_config(store, action).await,
        CliCommand::Sessions => run_sessions(store).await,
        CliCommand::Update { .. } | CliCommand::Uninstall { .. } => Ok(()),
    }
}

async fn run_config(store: &LocalEventStore, action: ConfigCommand) -> anyhow::Result<()> {
    let mut settings = store.load_settings().await?;
    match action {
        ConfigCommand::Handoff {
            summarize_with,
            minimum_events,
            clear,
        } => {
            if clear {
                settings.handoff = None;
            } else {
                let target = summarize_with
                    .ok_or_else(|| anyhow!(t!(cli::CONFIG_SUMMARIZE_WITH_REQUIRED).to_string()))?;
                let registry = store.load_registry().await?;
                registry.harness(&target)?;
                settings.handoff = Some(HandoffPolicy {
                    summarize_with: target,
                    minimum_events,
                });
            }
            store.save_settings(&settings).await?;
            write_stdout_line(t!(cli::CONFIG_HANDOFF_UPDATED))?;
            Ok(())
        }
        ConfigCommand::AddDir { path } => {
            if !settings.additional_directories.contains(&path) {
                settings.additional_directories.push(path);
            }
            store.save_settings(&settings).await?;
            write_stdout_line(t!(cli::CONFIG_DIR_ADDED))?;
            Ok(())
        }
        ConfigCommand::ClearDirs => {
            settings.additional_directories.clear();
            store.save_settings(&settings).await?;
            write_stdout_line(t!(cli::CONFIG_DIRS_CLEARED))?;
            Ok(())
        }
        ConfigCommand::Storage(limits) => run_history_limits(store, settings, limits).await,
    }
}

const BYTES_PER_MIB: u64 = 1024 * 1024;

async fn run_history_limits(
    store: &LocalEventStore,
    settings: LocalSettings,
    limits: HistoryLimitArguments,
) -> anyhow::Result<()> {
    let current = settings.storage;
    let requested = StorageSettings {
        max_sessions: limits.max_sessions.unwrap_or(current.max_sessions),
        max_session_age_days: limits.max_age_days.unwrap_or(current.max_session_age_days),
        max_db_bytes: limits.max_db_mib.map_or(current.max_db_bytes, |mebibytes| {
            mebibytes.saturating_mul(BYTES_PER_MIB)
        }),
    };
    if requested != current {
        store
            .save_settings(&LocalSettings {
                storage: requested.clone(),
                ..settings
            })
            .await?;
        write_stdout_line(t!(cli::CONFIG_STORAGE_UPDATED))?;
    }
    write_stdout_line(t!(
        cli::CONFIG_STORAGE_MAX_SESSIONS,
        limit = history_limit(requested.max_sessions)
    ))?;
    write_stdout_line(t!(
        cli::CONFIG_STORAGE_MAX_AGE_DAYS,
        limit = history_limit(requested.max_session_age_days)
    ))?;
    write_stdout_line(t!(
        cli::CONFIG_STORAGE_MAX_DB_MIB,
        limit = history_limit(requested.max_db_bytes.div_ceil(BYTES_PER_MIB))
    ))?;
    Ok(())
}

fn history_limit(value: u64) -> String {
    if value == 0 {
        t!(cli::CONFIG_STORAGE_NO_LIMIT).into_owned()
    } else {
        value.to_string()
    }
}

async fn run_sessions(store: &LocalEventStore) -> anyhow::Result<()> {
    let sessions = store.recent_sessions().await?;
    if sessions.is_empty() {
        write_stdout_line(t!(cli::SESSIONS_NONE))?;
        return Ok(());
    }
    for item in sessions {
        write_stdout_line(format_args!("{}\t{}", item.id, item.cwd))?;
    }
    Ok(())
}
