use super::support::*;

#[tokio::test]
async fn mid_turn_idle_requeue() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let marker = world.path("steer-idle-turn-active");
    let mut scenario = base_scenario(&world);
    scenario.capabilities.mid_turn_steer = true;
    scenario.steer.accept = false;
    scenario.steer.texts_file = Some(world.path("steer-idle-texts").display().to_string());
    scenario.prompts = vec![
        PromptScript {
            expect_text: Some("slow steer".into()),
            ack: None,
            steps: vec![
                Step::WriteFile {
                    path: marker.display().to_string(),
                    content: "dispatched".into(),
                },
                Step::WaitSteer { count: Some(2) },
                text("steer-echo:missing"),
                finish(),
            ],
        },
        echo_script(),
    ];
    scenario.repeat_last_prompt = true;
    world.seed_fake_harness("main", &scenario);

    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("slow steer\r")?;
    wait_for_file(&marker, 5).await?;
    pty.write_str("first idle\r")?;
    let steered_texts = world.path("steer-idle-texts");
    wait_until("the first steered text at the harness", async || {
        let texts = std::fs::read_to_string(&steered_texts)?;
        anyhow::ensure!(texts.lines().any(|line| line == "first idle"), "{texts:?}");
        Ok(())
    })
    .await?;
    pty.write_str("second idle\r")?;
    wait_screen(&pty, "steer-echo:missing", 5).await?;
    wait_screen(&pty, "echo(model-alpha): first idle", 5).await?;
    wait_screen(&pty, "echo(model-alpha): second idle", 5).await?;
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "idle steering requeue TUI exited with {:?}",
        outcome.status
    );
    let out = plain_text(&outcome.output);
    assert!(
        out.contains("echo(model-alpha): second idle"),
        "idle steered input missing from output"
    );
    let texts = std::fs::read_to_string(world.path("steer-idle-texts")).unwrap_or_default();
    let steered: Vec<&str> = texts.lines().collect();
    assert_eq!(
        steered.iter().filter(|line| **line == "first idle").count(),
        1,
        "idle steering input was re-forwarded or dropped: {steered:?}"
    );
    assert_eq!(
        steered
            .iter()
            .filter(|line| **line == "second idle")
            .count(),
        1,
        "follow-up steering input was re-forwarded or dropped: {steered:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}
