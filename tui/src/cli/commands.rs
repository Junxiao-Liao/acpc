use std::path::Path;

use acpc_core::{HandoffPolicy, LocalEventStore, LocalSettings, StorageSettings};
use anyhow::anyhow;
use rust_i18n::t;

use crate::arguments::{CliCommand, ConfigCommand, HistoryLimitArguments};
use crate::cli::terminal_output::{write_stdout_line, write_stdout_table};
use crate::strings::cli;
use crate::time_ago::time_ago;

pub(crate) async fn run(
    store: &LocalEventStore,
    command: CliCommand,
    cwd: Option<&Path>,
) -> anyhow::Result<()> {
    match command {
        CliCommand::Harness { action } => {
            Box::pin(super::harness_cmd::run_harness(store, action, cwd)).await
        }
        CliCommand::Tiers { action } => super::tiers_cmd::run_tiers(store, action).await,
        CliCommand::Config { action } => run_config(store, action).await,
        CliCommand::Sessions => run_sessions(store).await,
        CliCommand::Update { .. } | CliCommand::Uninstall { .. } => Ok(()),
    }
}

async fn run_config(store: &LocalEventStore, action: ConfigCommand) -> anyhow::Result<()> {
    match action {
        ConfigCommand::Handoff {
            summarize_with,
            minimum_events,
            clear,
        } => {
            let handoff = if clear {
                None
            } else {
                let target = summarize_with
                    .ok_or_else(|| anyhow!(t!(cli::CONFIG_SUMMARIZE_WITH_REQUIRED).to_string()))?;
                store.load_registry().await?.harness(&target)?;
                Some(HandoffPolicy {
                    summarize_with: target,
                    minimum_events,
                })
            };
            let harness = handoff.as_ref().map_or_else(
                || t!(cli::CONFIG_HANDOFF_OFF).into_owned(),
                |policy| policy.summarize_with.clone(),
            );
            change_settings(store, |settings| settings.handoff = handoff).await?;
            write_stdout_line(t!(cli::CONFIG_HANDOFF_UPDATED, harness = harness))?;
            Ok(())
        }
        ConfigCommand::AddDir { path } => {
            let path = absolute_folder(&path)?;
            let settings = change_settings(store, |settings| {
                if !settings.additional_directories.contains(&path) {
                    settings.additional_directories.push(path);
                }
            })
            .await?;
            let folders = settings.additional_directories.join(", ");
            write_stdout_line(t!(cli::CONFIG_DIR_ADDED, folders = folders))?;
            Ok(())
        }
        ConfigCommand::ClearDirs => {
            change_settings(store, |settings| settings.additional_directories.clear()).await?;
            write_stdout_line(t!(cli::CONFIG_DIRS_CLEARED))?;
            Ok(())
        }
        ConfigCommand::Storage(limits) => run_history_limits(store, limits).await,
    }
}

fn absolute_folder(path: &str) -> anyhow::Result<String> {
    let folder = std::fs::canonicalize(path).or_else(|_| std::path::absolute(path))?;
    Ok(folder.to_string_lossy().into_owned())
}

async fn change_settings(
    store: &LocalEventStore,
    change: impl FnOnce(&mut LocalSettings) + Send + 'static,
) -> anyhow::Result<LocalSettings> {
    store
        .update_settings(|settings| {
            change(settings);
            Ok(())
        })
        .await
}

const BYTES_PER_MIB: u64 = 1024 * 1024;

async fn run_history_limits(
    store: &LocalEventStore,
    limits: HistoryLimitArguments,
) -> anyhow::Result<()> {
    let current = store.load_settings().await?.storage;
    let requested = StorageSettings {
        max_sessions: limits.max_sessions.unwrap_or(current.max_sessions),
        max_session_age_days: limits.max_age_days.unwrap_or(current.max_session_age_days),
        max_db_bytes: limits.max_db_mib.map_or(current.max_db_bytes, |mebibytes| {
            mebibytes.saturating_mul(BYTES_PER_MIB)
        }),
    };
    if requested != current {
        let storage = requested.clone();
        change_settings(store, |settings| settings.storage = storage).await?;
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
        t!(cli::NO_LIMIT).into_owned()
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
    let rows = sessions
        .into_iter()
        .map(|session| {
            [
                session.id.to_string(),
                session.cwd,
                time_ago(session.last_activity_ms),
                session.harness.unwrap_or_default(),
                session.title.unwrap_or_default(),
            ]
        })
        .collect::<Vec<_>>();
    write_stdout_table(&rows)?;
    Ok(())
}
