use super::support::*;

pub async fn mutate_history_replacement(data_dir: &Path) -> anyhow::Result<()> {
    let connection = acpc_e2e::db_fixtures::connect(data_dir).await?;
    let mut rows = connection
        .query(
            "SELECT logical_session_id, MAX(seq) FROM session_events GROUP BY logical_session_id",
            (),
        )
        .await?;
    let (session_id, mut seq) = {
        let row = rows
            .next()
            .await?
            .ok_or_else(|| anyhow::anyhow!("no seeded session events"))?;
        (row.get::<String>(0)?, row.get::<i64>(1)?)
    };
    drop(rows);
    let updates = [
        json!({"sessionUpdate": "agent_message", "messageId": "replace-me", "content": [{"type": "text", "text": "outdated replacement source"}]}),
        json!({"sessionUpdate": "tool_call", "toolCallId": "remove-tool", "title": "temporary tool", "status": "running"}),
        json!({"sessionUpdate": "agent_message", "messageId": "replace-me", "content": [{"type": "text", "text": "replacement survived tool"}]}),
        json!({"sessionUpdate": "agent_message", "messageId": "delete-me", "content": [{"type": "text", "text": "deleted message marker"}]}),
        json!({"sessionUpdate": "agent_message", "messageId": "delete-me", "content": null}),
        json!({"sessionUpdate": "tool_call_update", "toolCallId": "remove-tool", "status": "deleted"}),
    ];
    let mut statements = Vec::new();
    for update in updates {
        seq += 1;
        let payload = serde_json::to_string(&agent_update(&update))?;
        statements.push(turso::BatchStatement::new(
            "INSERT INTO session_events (logical_session_id, seq, kind, payload) VALUES (?, ?, ?, ?)",
            (session_id.clone(), seq, "agent_update", payload),
        )?);
    }
    connection
        .transactional_batch(
            statements,
            turso::transaction::TransactionBehavior::Immediate,
        )
        .await?;
    Ok(())
}

#[tokio::test]
async fn history_replacement_deletion_and_live_decision() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = resume_scenario(&world);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Permission(PermissionStep {
                id: "pty-permission".into(),
                title: "live approval survives paging".into(),
                ..PermissionStep::default()
            }),
            finish(),
        ],
    }];
    world.seed_fake_harness("main", &scenario);
    let cwd = canonical_workspace(&world);
    seed_turn_history(&world.data_dir, &cwd, 13, false, false).await?;
    mutate_history_replacement(&world.data_dir).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "replacement survived tool", 8).await?;
    for stale in [
        "outdated replacement source",
        "deleted message marker",
        "temporary tool",
    ] {
        let screen = pty.screen_text();
        assert!(
            !screen.contains(stale),
            "{stale} visible on screen:\n{screen}"
        );
        let output = plain_output(&pty);
        assert!(!output.contains(stale), "{stale} painted in output stream");
    }
    pty.write_str("approval keep\r")?;
    wait_screen(&pty, "live approval survives paging", 6).await?;
    page_until_visible(&pty, "answer-0", 10, 100).await?;
    let screen = pty.screen_text();
    assert!(
        screen.contains("live approval survives paging"),
        "live decision lost after paging:\n{screen}"
    );
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "replacement/decision history exited with {:?}",
        outcome.status
    );
    Ok(())
}
