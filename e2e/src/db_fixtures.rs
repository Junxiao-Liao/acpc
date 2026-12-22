use std::path::Path;

pub async fn connect(data_dir: &Path) -> anyhow::Result<turso::Connection> {
    let path = data_dir.join("acpc.db");
    let text = path
        .to_str()
        .ok_or_else(|| anyhow::anyhow!("db path is not valid UTF-8"))?;
    let database = turso::Builder::new_local(text).build().await?;
    let connection = database.connect()?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(connection)
}

pub async fn user_version(data_dir: &Path) -> anyhow::Result<i64> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query("PRAGMA user_version", ()).await?;
    if let Some(row) = rows.next().await? {
        return Ok(row.get(0)?);
    }
    Ok(0)
}

pub async fn table_names(data_dir: &Path) -> anyhow::Result<Vec<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT name FROM sqlite_master WHERE type = 'table' ORDER BY name",
            (),
        )
        .await?;
    let mut names = Vec::new();
    while let Some(row) = rows.next().await? {
        names.push(row.get::<String>(0)?);
    }
    Ok(names)
}

pub async fn table_columns(data_dir: &Path, table: &str) -> anyhow::Result<Vec<String>> {
    let connection = connect(data_dir).await?;
    let mut rows = connection
        .query(format!("PRAGMA table_info({table})"), ())
        .await?;
    let mut columns = Vec::new();
    while let Some(row) = rows.next().await? {
        columns.push(row.get::<String>(1)?);
    }
    Ok(columns)
}

pub async fn scalar_count(data_dir: &Path, sql: &str) -> anyhow::Result<i64> {
    let connection = connect(data_dir).await?;
    let mut rows = connection.query(sql, ()).await?;
    if let Some(row) = rows.next().await? {
        return Ok(row.get(0)?);
    }
    Ok(0)
}

pub async fn seed_legacy_v0(data_dir: &Path) -> anyhow::Result<()> {
    std::fs::create_dir_all(data_dir)?;
    let connection = connect(data_dir).await?;
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS sessions (
                logical_session_id TEXT PRIMARY KEY NOT NULL,
                cwd TEXT NOT NULL,
                created_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS session_events (
                logical_session_id TEXT NOT NULL,
                seq INTEGER NOT NULL CHECK (seq > 0),
                kind TEXT NOT NULL,
                payload TEXT NOT NULL,
                PRIMARY KEY (logical_session_id, seq)
            );
            CREATE TABLE IF NOT EXISTS harnesses (
                harness_id TEXT PRIMARY KEY NOT NULL,
                command TEXT NOT NULL,
                consumer_subscription INTEGER NOT NULL DEFAULT 0,
                login_command TEXT,
                created_at_ms INTEGER NOT NULL,
                updated_at_ms INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS local_settings (
                id INTEGER PRIMARY KEY NOT NULL,
                tier_mode TEXT
            );
            INSERT OR IGNORE INTO local_settings (id, tier_mode) VALUES (1, 'solo');
            INSERT OR IGNORE INTO sessions (logical_session_id, cwd, created_at_ms)
                VALUES ('legacy-session-0000-0000-000000000000', '/tmp/legacy', 1000);
            INSERT OR IGNORE INTO session_events (logical_session_id, seq, kind, payload)
                VALUES ('legacy-session-0000-0000-000000000000', 1, 'session_created', '{}');
            INSERT OR IGNORE INTO harnesses (harness_id, command, created_at_ms, updated_at_ms)
                VALUES ('legacy-harness', '/bin/legacy', 1000, 1000);",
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
    let mut rows = connection
        .query(
            "SELECT name, value FROM harness_env WHERE harness_id = ? ORDER BY position",
            [harness_id],
        )
        .await?;
    let mut entries = Vec::new();
    while let Some(row) = rows.next().await? {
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
