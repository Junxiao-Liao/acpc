use super::support::*;

#[tokio::test]
async fn cloud_index_repair_survives_deleted_and_damaged_rows() -> anyhow::Result<()> {
    if !cloud_enabled() {
        return Ok(());
    }
    let boot = boot_cloud(true, false).await?;
    let CloudBoot {
        directory,
        runtime,
        mut fixture,
        host,
        token,
        ..
    } = boot;
    let chat = create_chat(&host, &token, json!({"title":"repair chat"})).await?;
    let chat = id_text(&chat)?;
    let (status, turn) = post_turn(
        &host,
        TurnRequest {
            chat: &chat,
            token: &token,
            text: "repair index",
            after_seq: 0,
            request_id: None,
            wait: TURN_TIMEOUT,
        },
    )
    .await?;
    ensure!(status == StatusCode::OK, "{status} {turn}");
    host.stop().await?;
    let database_path = directory.path().join("cloud.sqlite3");
    {
        let connection = connect_cloud_database(&database_path).await?;
        connection
            .execute(
                "DELETE FROM chat_turn_index WHERE chat_id = ?",
                [chat.as_str()],
            )
            .await?;
        connection
            .execute(
                "DELETE FROM chat_turn_bindings WHERE chat_id = ?",
                [chat.as_str()],
            )
            .await?;
    }
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let (status, repaired) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history"),
            &token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && repaired
                .get("events")
                .and_then(Value::as_array)
                .is_some_and(|events| !events.is_empty()),
        "{status} {repaired}"
    );
    host.stop().await?;
    {
        let connection = connect_cloud_database(&database_path).await?;
        let mut rows = connection
            .query(
                "SELECT COUNT(*) FROM chat_turn_index WHERE chat_id = ? AND harness IS NULL AND model IS NULL AND native_session_id IS NULL",
                [chat.as_str()],
            )
            .await?;
        let row = rows.next().await?.context("missing index count row")?;
        let count: i64 = row.get(0)?;
        ensure!(count == 1, "repaired index count was {count}");
        connection
            .execute(
                "UPDATE chat_turn_index SET answer_seq = start_seq WHERE chat_id = ?",
                [chat.as_str()],
            )
            .await?;
    }
    let host = fixture.start(&runtime).await?;
    let token = native_login(&host, &mut fixture.smtp, EMAIL).await?;
    let (status, repaired) = host
        .api_json(
            Method::GET,
            &format!("/api/cloud/chats/{chat}/history"),
            &token,
            None,
        )
        .await?;
    ensure!(
        status == StatusCode::OK
            && repaired
                .get("events")
                .and_then(Value::as_array)
                .is_some_and(|events| !events.is_empty()),
        "{status} {repaired}"
    );
    Ok(())
}
