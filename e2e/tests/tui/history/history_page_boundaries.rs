use super::support::*;

pub async fn seed_history_boundary(data_dir: &Path, cwd: &str, count: i64) -> anyhow::Result<()> {
    let session_id = Uuid::new_v4().to_string();
    let mut events = vec![
        json!({"kind": "session_created"}),
        json!({"kind": "harness_bound", "harness_id": "main", "native_session_id": "sess-single", "cwd": cwd}),
    ];
    for _seq in 3..(count - 1) {
        events.push(agent_update(
            &json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "x"}}),
        ));
    }
    events.push(agent_update(
        &json!({"sessionUpdate": "agent_message", "content": {"type": "text", "text": format!("boundary-{count}")}}),
    ));
    events.push(json!({"kind": "prompt_finished"}));
    insert_seed(data_dir, &session_id, cwd, now_ms() + count, events).await
}

#[tokio::test]
async fn history_page_boundaries() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let cwd = canonical_workspace(&world);
    for count in [255i64, 256, 257, 513] {
        seed_history_boundary(&world.data_dir, &cwd, count).await?;
        let pty = spawn_tui(&world, &["--continue"])?;
        wait_output(&pty, &format!("boundary-{count}"), 6).await?;
        exit_tui(&pty).await?;
        let outcome = pty.wait_exit(10).await?;
        assert!(
            outcome.status.success(),
            "history boundary {count} exited with {:?}",
            outcome.status
        );
        let out = plain_text(&outcome.output);
        assert!(
            out.contains(&format!("boundary-{count}")),
            "history boundary {count} missing tail: {}",
            tail_slice(&out, 600)
        );
        assert!(
            !out.contains("History refresh failed"),
            "history boundary {count} refresh error: {}",
            tail_slice(&out, 600)
        );
    }
    Ok(())
}
