use super::super::support::*;

fn lead_thought(text: &str) -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "agent_thought_chunk",
            "messageId": "lead-live-thought",
            "content": {"type": "text", "text": text},
        }),
    }
}

fn live_thinking_row(screen: &str) -> anyhow::Result<(u16, u16)> {
    for (row, line) in screen.lines().enumerate() {
        if let Some(index) = line.find("▸ Thinking")
            && line.contains('…')
        {
            let column = line[..index].chars().count() as u16 + 1;
            return Ok((column, row as u16 + 1));
        }
    }
    anyhow::bail!("missing live lead thinking header:\n{screen}")
}

fn fallback_lead_prompts(
    release_thought: &Path,
    release_finish: &Path,
    worker_gate: &Path,
) -> Vec<PromptScript> {
    vec![
        script(vec![
            lead_thought("LEAD_STREAM_ALPHA lead-thought-end-a ```acpc-delegate\n"),
            Step::WaitFile {
                path: release_thought.display().to_string(),
                timeout_ms: None,
            },
            lead_thought("LEAD_STREAM_BETA lead-thought-end-b"),
            Step::WaitFile {
                path: release_finish.display().to_string(),
                timeout_ms: None,
            },
            text(
                "```acpc-delegate\n{\"action\":\"delegate\",\"tasks\":[{\"label\":\"helper\",\"task\":\"fallback worker task\"}]}\n```",
            ),
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT OPERATION RESULTS".into(),
            },
            Step::WriteFile {
                path: worker_gate.display().to_string(),
                content: "release".into(),
            },
            finish(),
        ]),
        script(vec![
            Step::ExpectPromptContains {
                text: "ACPC SUBAGENT UPDATE".into(),
            },
            text("lead-final: fallback thought streamed"),
            finish(),
        ]),
    ]
}

#[tokio::test]
async fn fallback_lead_thinking_streams_before_delegation_finishes() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release_thought = world.path("release-lead-thought");
    let release_finish = world.path("release-lead-finish");
    let worker_gate = world.path("fallback-worker-gate");
    let mut lead = lead_scenario(
        &world,
        fallback_lead_prompts(&release_thought, &release_finish, &worker_gate),
    );
    lead.capabilities.mcp_http = false;
    lead.expect_delegation_env = None;
    let worker = worker_scenario(
        &world,
        vec![
            worker_usage(),
            Step::WaitFile {
                path: worker_gate.display().to_string(),
                timeout_ms: None,
            },
            text("worker-done({{model}}): ok"),
            finish(),
        ],
    );
    let main = main_scenario(&world);
    seed_harnesses(
        &world,
        &[
            ("main", &main, true),
            ("lead", &lead, false),
            ("worker", &worker, false),
        ],
    );
    mark_worker_consumer(&world).await?;
    let pty = spawn_tui(
        &world,
        &[
            "--harness",
            "lead",
            "--worker",
            "worker",
            "--worker-model",
            "model-beta",
            "--allow-automated-workers",
        ],
        COLS,
    )?;
    type_prompt(&pty, "stream lead fallback").await?;

    let screen = wait_until_screen(&pty, "the live thought with its line", |screen| {
        live_thinking_row(screen).is_ok() && screen.contains("(1 line)")
    })
    .await?;
    let (click_col, row) = live_thinking_row(&screen)?;
    let header = screen.lines().nth(row as usize - 1).unwrap_or_default();
    assert!(
        header.contains("(1 line)") && header.contains("lead/model-alpha"),
        "live lead thought used the wrong summary or actor: {header:?}\n{screen}"
    );
    assert!(
        !screen.contains("LEAD_STREAM_ALPHA"),
        "collapsed live lead thought leaked its body:\n{screen}"
    );
    pty.write(&mouse_click(click_col, row))?;
    wait_screen(&pty, "LEAD_STREAM_ALPHA", 5).await?;
    assert_screen_absent(&pty, "\"action\":\"delegate\"");
    std::fs::write(&release_thought, "release")?;
    wait_screen(&pty, "LEAD_STREAM_BETA", 6).await?;
    assert_screen_absent(&pty, "lead-final:");
    assert_screen_absent(&pty, "\"action\":\"delegate\"");

    std::fs::write(&release_finish, "release")?;
    wait_until_screen(&pty, "the last answer and the end of the turn", |screen| {
        screen.contains("lead-final: fallback thought streamed")
            && screen.contains("▸ Type a message")
    })
    .await?;
    acpc_e2e::tui_support::assert_screen(&pty, "✓ Worker · helper · done");
    let screen = pty.screen_text();
    ensure!(
        !conversation_without_folded_messages(&screen).contains("worker-done(model-beta): ok"),
        "the text of the worker is outside its folded message:\n{screen}"
    );
    acpc_e2e::tui_support::assert_screen_absent(&pty, "\"action\":\"delegate\"");
    let screen = pty.screen_text();
    let thought_header = screen
        .lines()
        .find(|line| line.contains("▾ Thought") && line.contains("lead/model-alpha"))
        .unwrap_or_else(|| panic!("expanded lead thought header missing:\n{screen}"));
    assert!(
        !thought_header.contains("[- collapse]"),
        "expanded lead thought kept obsolete chrome: {thought_header:?}\n{screen}"
    );
    acpc_e2e::tui_support::assert_screen(&pty, "LEAD_STREAM_ALPHA");
    acpc_e2e::tui_support::assert_screen(&pty, "LEAD_STREAM_BETA");

    exit_success(pty, "fallback lead streaming TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
