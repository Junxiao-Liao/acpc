pub(super) async fn ensure_schema_compatibility(
    connection: &turso::Connection,
) -> anyhow::Result<()> {
    ensure_table_column(
        connection,
        "harnesses",
        "default_model",
        "ALTER TABLE harnesses ADD COLUMN default_model TEXT",
    )
    .await?;
    ensure_table_column(
        connection,
        "local_settings",
        "layering_policy",
        "ALTER TABLE local_settings ADD COLUMN layering_policy TEXT NOT NULL DEFAULT 'flexible'",
    )
    .await?;
    ensure_table_column(
        connection,
        "fusion_profiles",
        "layering_policy",
        "ALTER TABLE fusion_profiles ADD COLUMN layering_policy TEXT NOT NULL DEFAULT 'flexible'",
    )
    .await?;
    ensure_table_column(
        connection,
        "local_settings",
        "theme",
        "ALTER TABLE local_settings ADD COLUMN theme TEXT NOT NULL DEFAULT 'auto'",
    )
    .await?;
    ensure_table_column(
        connection,
        "local_settings",
        "approval_mode",
        "ALTER TABLE local_settings ADD COLUMN approval_mode TEXT NOT NULL DEFAULT 'manual'",
    )
    .await?;
    ensure_table_column(
        connection,
        "sessions",
        "parent_session_id",
        "ALTER TABLE sessions ADD COLUMN parent_session_id TEXT",
    )
    .await?;
    ensure_table_column(
        connection,
        "sessions",
        "fork_seq",
        "ALTER TABLE sessions ADD COLUMN fork_seq INTEGER",
    )
    .await?;
    ensure_table_column(
        connection,
        "sessions",
        "title",
        "ALTER TABLE sessions ADD COLUMN title TEXT",
    )
    .await?;
    ensure_table_column(
        connection,
        "local_settings",
        "bridge_origin",
        "ALTER TABLE local_settings ADD COLUMN bridge_origin TEXT",
    )
    .await?;
    ensure_table_column(
        connection,
        "local_settings",
        "bridge_enabled",
        "ALTER TABLE local_settings ADD COLUMN bridge_enabled INTEGER NOT NULL DEFAULT 0",
    )
    .await
}

async fn ensure_table_column(
    connection: &turso::Connection,
    table: &str,
    column: &str,
    alteration: &str,
) -> anyhow::Result<()> {
    let mut rows = connection
        .query(format!("PRAGMA table_info({table})"), ())
        .await?;
    let mut has_column = false;
    while let Some(row) = rows.next().await? {
        let name: String = row.get(1)?;
        if name == column {
            has_column = true;
            break;
        }
    }
    drop(rows);
    if has_column {
        return Ok(());
    }
    if let Err(error) = connection.execute(alteration, ()).await {
        let mut rows = connection
            .query(format!("PRAGMA table_info({table})"), ())
            .await?;
        let mut appeared = false;
        while let Some(row) = rows.next().await? {
            let name: String = row.get(1)?;
            if name == column {
                appeared = true;
                break;
            }
        }
        drop(rows);
        if !appeared {
            return Err(error.into());
        }
    }
    Ok(())
}
