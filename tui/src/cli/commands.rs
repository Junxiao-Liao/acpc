use std::path::Path;

use acpc_core::{HandoffPolicy, LocalEventStore, LocalSettings, StorageSettings};
use anyhow::{anyhow, bail};
use rust_i18n::t;

use crate::arguments::{CliCommand, ConfigCommand, HistoryLimitArguments, SessionsCommand};
use crate::cli::saved_sessions::find_session;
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
        CliCommand::Sessions { action } => match action {
            None | Some(SessionsCommand::List) => run_sessions(store).await,
            Some(SessionsCommand::Delete { id }) => delete_session(store, &id).await,
        },
        CliCommand::Resume(_) | CliCommand::Update { .. } | CliCommand::Uninstall { .. } => Ok(()),
    }
}

async fn run_config(store: &LocalEventStore, action: ConfigCommand) -> anyhow::Result<()> {
    match action {
        ConfigCommand::Show => show_config(store).await,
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
        ConfigCommand::RemoveDir { path } => remove_dir(store, &path).await,
        ConfigCommand::ClearDirs => {
            change_settings(store, |settings| settings.additional_directories.clear()).await?;
            write_stdout_line(t!(cli::CONFIG_DIRS_CLEARED))?;
            Ok(())
        }
        ConfigCommand::Storage(limits) => run_history_limits(store, limits).await,
    }
}

async fn show_config(store: &LocalEventStore) -> anyhow::Result<()> {
    let settings = store.load_settings().await?;
    match settings.handoff {
        Some(policy) => write_stdout_line(t!(
            cli::CONFIG_HANDOFF_POLICY,
            harness = policy.summarize_with,
            minimum_events = policy.minimum_events
        ))?,
        None => write_stdout_line(t!(
            cli::CONFIG_HANDOFF_UPDATED,
            harness = t!(cli::CONFIG_HANDOFF_OFF)
        ))?,
    }
    if settings.additional_directories.is_empty() {
        write_stdout_line(t!(cli::CONFIG_DIRS_CLEARED))?;
    } else {
        write_stdout_line(t!(
            cli::CONFIG_DIR_ADDED,
            folders = settings.additional_directories.join(", ")
        ))?;
    }
    write_storage_limits(&settings.storage)?;
    Ok(())
}

async fn remove_dir(store: &LocalEventStore, raw_path: &str) -> anyhow::Result<()> {
    let canonical = absolute_folder(raw_path)?;
    let exact = raw_path.to_owned();
    let removed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let flag = std::sync::Arc::clone(&removed);
    store
        .update_settings(move |settings| {
            let before = settings.additional_directories.len();
            settings
                .additional_directories
                .retain(|dir| dir != &exact && dir != &canonical);
            flag.store(
                settings.additional_directories.len() < before,
                std::sync::atomic::Ordering::Relaxed,
            );
            Ok(())
        })
        .await?;
    if !removed.load(std::sync::atomic::Ordering::Relaxed) {
        bail!(t!(cli::CONFIG_DIR_NOT_FOUND, path = raw_path).to_string());
    }
    write_stdout_line(t!(cli::CONFIG_DIR_REMOVED, path = raw_path))?;
    Ok(())
}

fn absolute_folder(path: &str) -> anyhow::Result<String> {
    let folder = dunce::canonicalize(path).or_else(|_| std::path::absolute(path))?;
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
    write_storage_limits(&requested)?;
    Ok(())
}

fn write_storage_limits(storage: &StorageSettings) -> std::io::Result<()> {
    write_stdout_line(t!(
        cli::CONFIG_STORAGE_MAX_SESSIONS,
        limit = history_limit(storage.max_sessions)
    ))?;
    write_stdout_line(t!(
        cli::CONFIG_STORAGE_MAX_AGE_DAYS,
        limit = history_limit(storage.max_session_age_days)
    ))?;
    write_stdout_line(t!(
        cli::CONFIG_STORAGE_MAX_DB_MIB,
        limit = history_limit(storage.max_db_bytes.div_ceil(BYTES_PER_MIB))
    ))?;
    Ok(())
}

async fn delete_session(store: &LocalEventStore, name: &str) -> anyhow::Result<()> {
    let id = find_session(store, name).await?;
    if !store.exists(id).await? {
        bail!(t!(cli::UNKNOWN_LOGICAL_SESSION, id = name).into_owned());
    }
    let lease = store
        .try_claim(id)
        .await?
        .ok_or_else(|| anyhow!(t!(cli::SESSION_ACTIVE_ELSEWHERE).into_owned()))?;
    let deleted = store.delete_session(id).await?;
    drop(lease);
    if !deleted {
        bail!(t!(cli::UNKNOWN_LOGICAL_SESSION, id = name).into_owned());
    }
    write_stdout_line(t!(cli::SESSION_DELETED, id = id))?;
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
