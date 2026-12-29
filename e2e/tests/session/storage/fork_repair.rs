use acpc_e2e::{acpc_world::AcpcWorld, db_fixtures as db};
use acpc_protocol::events::Event;
use serde_json::{Value, json};
use uuid::Uuid;

fn copied_events(lead: Uuid) -> Vec<Event> {
    [
        json!({"sessionUpdate": "agent_message_chunk", "tier": "lead", "content": {"type": "text", "text": "kept"}}),
        json!({"sessionUpdate": "subagent_update", "sessionId": "scout", "tier": "worker", "parent_session_id": lead}),
        json!({"sessionUpdate": "session_message", "senderSessionId": "scout", "recipientSessionId": lead}),
    ]
    .into_iter()
    .map(|update| Event::OrchestrationUpdate {
        session_id: lead.to_string(),
        update,
    })
    .chain([Event::OrchestrationUpdate {
        session_id: "scout".to_owned(),
        update: json!({"sessionUpdate": "session_message", "tier": "worker", "senderSessionId": lead, "recipientSessionId": "scout"}),
    }])
    .collect()
}

async fn updates_of(world: &AcpcWorld, id: Uuid) -> anyhow::Result<Vec<Value>> {
    let store = db::open_store(&world.data_dir).await?;
    let rows = store.replay(id, 1).await?;
    Ok(rows
        .iter()
        .map(|row| serde_json::to_value(&row.event))
        .collect::<Result<_, _>>()?)
}

#[tokio::test]
async fn forks_of_older_versions_get_their_own_session_id() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let cwd = world.workspace.display().to_string();
    let [source, fork, fork_of_fork, deleted, orphaned_fork] =
        std::array::from_fn(|_| Uuid::new_v4());
    let store = db::open_store(&world.data_dir).await?;
    for (id, lead) in [
        (source, source),
        (fork, source),
        (fork_of_fork, source),
        (orphaned_fork, deleted),
    ] {
        store.create(id, &cwd).await?;
        store.append_batch(id, copied_events(lead)).await?;
    }
    drop(store);
    let connection = db::connect(&world.data_dir).await?;
    for (id, parent) in [
        (fork, source),
        (fork_of_fork, fork),
        (orphaned_fork, deleted),
    ] {
        connection
            .execute(
                "UPDATE sessions SET parent_session_id = ?, fork_seq = 5 WHERE logical_session_id = ?",
                [parent.to_string(), id.to_string()],
            )
            .await?;
    }
    connection.execute_batch("PRAGMA user_version = 12").await?;
    drop(connection);

    for id in [source, fork, fork_of_fork, orphaned_fork] {
        let expected: Vec<Value> = copied_events(id)
            .iter()
            .map(serde_json::to_value)
            .collect::<Result<_, _>>()?;
        assert_eq!(updates_of(&world, id).await?, expected, "session {id}");
    }
    Ok(())
}
