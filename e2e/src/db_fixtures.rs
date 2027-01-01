use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::sqlite::Connection;

pub async fn connect(data_dir: &Path) -> anyhow::Result<Connection> {
    connect_to(&data_dir.join("acpc.db")).await
}

pub async fn connect_to(database: &Path) -> anyhow::Result<Connection> {
    Connection::open(database).await
}

pub fn log_database(data_dir: &Path) -> PathBuf {
    data_dir.join("logs").join("log.db")
}

pub async fn logged_errors(data_dir: &Path) -> anyhow::Result<Vec<Value>> {
    let database = log_database(data_dir);
    if !database.exists() || user_version_of(&database).await? == 0 {
        return Ok(Vec::new());
    }
    connect_to(&database)
        .await?
        .query(
            "SELECT component, event, message, session_id, details, times, run_id,
                last_at_ms - first_at_ms FROM errors ORDER BY id",
            (),
        )
        .await?
        .map(|row| {
            let details = row.get::<Option<String>>(4)?.unwrap_or_default();
            Ok(json!({
                "component": row.get::<String>(0)?,
                "event": row.get::<String>(1)?,
                "message": row.get::<String>(2)?,
                "session_id": row.get::<Option<String>>(3)?,
                "details": serde_json::from_str::<Value>(&details).unwrap_or_default(),
                "times": row.get::<i64>(5)?,
                "run_id": row.get::<String>(6)?,
                "lasted_ms": row.get::<i64>(7)?,
            }))
        })
        .collect()
}

pub async fn user_version(data_dir: &Path) -> anyhow::Result<i64> {
    user_version_of(&data_dir.join("acpc.db")).await
}

pub async fn user_version_of(database: &Path) -> anyhow::Result<i64> {
    let connection = connect_to(database).await?;
    let mut rows = connection.query("PRAGMA user_version", ()).await?;
    if let Some(row) = rows.next() {
        return row.get(0);
    }
    Ok(0)
}

pub async fn table_names(data_dir: &Path) -> anyhow::Result<Vec<String>> {
    table_names_in(&data_dir.join("acpc.db")).await
}

pub async fn table_names_in(database: &Path) -> anyhow::Result<Vec<String>> {
    let connection = connect_to(database).await?;
    let rows = connection
        .query(
            "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
            (),
        )
        .await?;
    let mut names = Vec::new();
    for row in rows {
        names.push(row.get::<String>(0)?);
    }
    Ok(names)
}

pub async fn query_plan(data_dir: &Path, query: &str) -> anyhow::Result<String> {
    let connection = connect(data_dir).await?;
    let rows = connection
        .query(format!("EXPLAIN QUERY PLAN {query}"), ())
        .await?;
    let mut steps = Vec::new();
    for row in rows {
        steps.push(row.get::<String>(3)?);
    }
    Ok(steps.join("; "))
}

pub async fn table_columns(data_dir: &Path, table: &str) -> anyhow::Result<Vec<String>> {
    let connection = connect(data_dir).await?;
    let rows = connection
        .query(format!("PRAGMA table_info({table})"), ())
        .await?;
    let mut columns = Vec::new();
    for row in rows {
        columns.push(row.get::<String>(1)?);
    }
    Ok(columns)
}

pub async fn scalar_count(data_dir: &Path, sql: &str) -> anyhow::Result<i64> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next() {
        return row.get(0);
    }
    Ok(0)
}

pub async fn seed_legacy_v0(data_dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let connection = connect(data_dir).await?;
    connection
        .execute_batch(
            "CREATE TABLE sessions (
                logical_session_id TEXT PRIMARY KEY NOT NULL,
                cwd TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TABLE session_events (
                logical_session_id TEXT NOT NULL,
                seq INTEGER NOT NULL CHECK (seq > 0),
                kind TEXT NOT NULL,
                payload TEXT NOT NULL,
                PRIMARY KEY (logical_session_id, seq),
                FOREIGN KEY (logical_session_id) REFERENCES sessions (logical_session_id) ON DELETE CASCADE
            );
            CREATE TABLE harnesses (
                harness_id TEXT PRIMARY KEY NOT NULL,
                command TEXT NOT NULL,
                consumer_subscription INTEGER NOT NULL DEFAULT 0,
                login_command TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE harness_env (
                harness_id TEXT NOT NULL,
                env_key TEXT NOT NULL,
                env_value TEXT NOT NULL,
                PRIMARY KEY (harness_id, env_key),
                FOREIGN KEY (harness_id) REFERENCES harnesses (harness_id) ON DELETE CASCADE
            );
            CREATE TABLE local_settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                tier_mode TEXT NOT NULL DEFAULT 'solo',
                lead_harness_id TEXT,
                lead_model_id TEXT,
                middle_harness_id TEXT,
                middle_model_id TEXT,
                worker_harness_id TEXT,
                worker_model_id TEXT,
                allow_automated_workers INTEGER NOT NULL DEFAULT 0,
                handoff_summarize_harness_id TEXT,
                handoff_minimum_events INTEGER NOT NULL DEFAULT 0,
                FOREIGN KEY (lead_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
                FOREIGN KEY (middle_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
                FOREIGN KEY (worker_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL,
                FOREIGN KEY (handoff_summarize_harness_id) REFERENCES harnesses (harness_id) ON DELETE SET NULL
            );
            INSERT INTO sessions (logical_session_id, cwd, created_at_ms)
                VALUES ('00000000-0000-4000-8000-000000000001', '/tmp/legacy', 1000);
            INSERT INTO session_events (logical_session_id, seq, kind, payload)
                VALUES ('00000000-0000-4000-8000-000000000001', 1, 'session_created', '{\"kind\":\"session_created\"}');
            INSERT INTO harnesses (harness_id, command, created_at_ms, updated_at_ms)
                VALUES ('legacy-harness', '/bin/legacy', 1000, 1000);
            INSERT INTO harness_env (harness_id, env_key, env_value)
                VALUES ('legacy-harness', 'LEGACY_FLAG', 'keep-me');
            INSERT INTO local_settings (id, tier_mode, lead_harness_id)
                VALUES (1, 'solo', 'legacy-harness');",
        )
        .await?;
    connection.execute_batch("PRAGMA user_version = 0").await?;
    Ok(())
}

pub async fn seed_future_version(data_dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let connection = connect(data_dir).await?;
    connection
        .execute_batch("CREATE TABLE IF NOT EXISTS sessions (logical_session_id TEXT PRIMARY KEY NOT NULL, cwd TEXT NOT NULL, created_at_ms INTEGER NOT NULL)")
        .await?;
    connection.execute_batch("PRAGMA user_version = 99").await?;
    Ok(())
}

pub fn seed_corrupted(data_dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    std::fs::write(
        data_dir.join("acpc.db"),
        b"this is not a sqlite database at all",
    )?;
    Ok(())
}

pub async fn harness_env(
    data_dir: &Path,
    harness_id: &str,
) -> anyhow::Result<Vec<(String, String)>> {
    let connection = connect(data_dir).await?;
    let rows = connection
        .query(
            "SELECT env_key, env_value FROM harness_env WHERE harness_id = ? ORDER BY env_key",
            [harness_id],
        )
        .await?;
    let mut entries = Vec::new();
    for row in rows {
        entries.push((row.get::<String>(0)?, row.get::<String>(1)?));
    }
    Ok(entries)
}

pub async fn set_approval_mode(data_dir: &Path, mode: &str) -> anyhow::Result<()> {
    let connection = connect(data_dir).await?;
    connection
        .execute(
            "UPDATE local_settings SET approval_mode = ? WHERE id = 1",
            [mode],
        )
        .await?;
    Ok(())
}

pub async fn open_store(data_dir: &Path) -> anyhow::Result<acpc_core::LocalEventStore> {
    acpc_core::LocalEventStore::open(data_dir).await
}
