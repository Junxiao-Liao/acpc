use super::support::*;
use std::path::Path;

fn worker_tool_running() -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "tool_call",
            "toolCallId": "worker-rich-tool",
            "title": "run shell",
            "kind": "execute",
            "status": "running",
            "rawInput": {"command": "cargo test WORKER_TOOL_COMMAND -- --exact", "shell": "sh"},
        }),
    }
}

fn worker_output_lines(start: usize, end: usize) -> String {
    (start..=end)
        .map(|index| format!("WORKER_TOOL_OUTPUT_{index:02} worker-out-end-{index:02}"))
        .collect::<Vec<_>>()
        .join("\n")
}

fn worker_tool_content_chunk() -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "tool_call_content_chunk",
            "toolCallId": "worker-rich-tool",
            "content": {
                "type": "content",
                "content": {"type": "text", "text": format!("{}\n", worker_output_lines(1, 4))},
            },
        }),
    }
}

fn worker_terminal_output_chunk() -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "terminal_output_chunk",
            "toolCallId": "worker-rich-tool",
            "output": {"output": worker_output_lines(5, 8)},
        }),
    }
}

fn worker_tool_completed() -> Step {
    Step::Update {
        update: json!({
            "sessionUpdate": "tool_call_update",
            "toolCallId": "worker-rich-tool",
            "status": "completed",
            "rawOutput": {"exitCode": 0},
        }),
    }
}

fn streaming_worker_steps(release_thought: &Path, release_tool: &Path) -> Vec<Step> {
    vec![
        Step::Update {
            update: json!({
                "sessionUpdate": "agent_thought_chunk",
                "messageId": "worker-live-thought",
                "content": {"type": "text", "text": "WORKER_STREAM_ALPHA worker-thought-end-a\n"},
            }),
        },
        Step::WaitFile {
            path: release_thought.display().to_string(),
            timeout_ms: Some(8_000),
        },
        Step::Update {
            update: json!({
                "sessionUpdate": "agent_thought_chunk",
                "messageId": "worker-live-thought",
                "content": {"type": "text", "text": "WORKER_STREAM_BETA worker-thought-end-b"},
            }),
        },
        worker_tool_running(),
        worker_tool_content_chunk(),
        Step::WaitFile {
            path: release_tool.display().to_string(),
            timeout_ms: Some(8_000),
        },
        worker_terminal_output_chunk(),
        worker_tool_completed(),
        Step::Notice {
            severity: "warning".into(),
            title: "WORKER_WARNING the quota is almost used up".into(),
            description: None,
        },
        worker_usage(),
        text("worker-stream-done(model-beta): ok\nparser.rs\t42 lines"),
        finish(),
    ]
}

const PROGRESS_OF_THE_WORKER: [&str; 6] = [
    "Thinking",
    "WORKER_STREAM_",
    "WORKER_TOOL_",
    "WORKER_WARNING",
    "worker-stream-done",
    "parser.rs",
];

fn assert_conversation_without_progress(pty: &PtySessionHandle, state: &str) {
    let screen = pty.screen_text();
    let conversation = conversation_without_folded_messages(&screen);
    assert!(
        conversation.contains(&format!("Worker · helper · {state}")),
        "the conversation does not name the worker as {state}:\n{screen}"
    );
    for progress in PROGRESS_OF_THE_WORKER {
        assert!(
            !conversation.contains(progress),
            "the conversation shows {progress:?} of the worker:\n{screen}"
        );
    }
}

async fn open_worker(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(ALT_WORKERS)?;
    wait_screen(pty, "▸ Workers", 5).await?;
    pty.write(ENTER)?;
    wait_screen(pty, "Activity", 5).await
}

async fn close_worker(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(ESC)?;
    wait_screen(pty, "▸ Workers", 5).await?;
    pty.write(ESC)?;
    wait_screen_clear(pty, &["▸ Workers"], 5).await
}

async fn assert_tool_opens_with_the_keyboard(pty: &PtySessionHandle) -> anyhow::Result<()> {
    assert_screen_absent(pty, "WORKER_TOOL_OUTPUT_");
    pty.write(ENTER)?;
    for shown in ["WORKER_TOOL_OUTPUT_01", "WORKER_TOOL_OUTPUT_08"] {
        wait_screen(pty, shown, 5).await?;
    }
    pty.write(ENTER)?;
    wait_screen_clear(pty, &["WORKER_TOOL_OUTPUT_01"], 5).await?;
    pty.write(CTRL_O)?;
    wait_screen(pty, "WORKER_TOOL_OUTPUT_01", 5).await?;
    pty.write(CTRL_O)?;
    wait_screen_clear(pty, &["WORKER_TOOL_OUTPUT_01"], 5).await?;
    Ok(())
}

async fn assert_worker_opens_from_the_conversation(pty: &PtySessionHandle) -> anyhow::Result<()> {
    close_worker(pty).await?;
    pty.write(ALT_T)?;
    wait_screen(pty, "▸ ▸ helper: worker-stream-done", 5).await?;
    pty.write(UP)?;
    wait_screen(pty, "▸ ✓ Worker · helper", 5).await?;
    pty.write(ENTER)?;
    wait_screen(pty, "acpc › Worker · helper", 5).await?;
    pty.write(ESC)?;
    wait_screen(pty, "▸ ✓ Worker · helper", 5).await?;
    pty.write(RIGHT)?;
    wait_screen(pty, "▸ Workers", 5).await?;
    Ok(())
}

#[tokio::test]
async fn the_progress_of_a_worker_is_shown_in_its_own_screen_only() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let release_thought = world.path("release-worker-thought");
    let release_tool = world.path("release-worker-tool");
    let lead = lead_scenario(
        &world,
        lead_scripts_single(
            "stream worker details",
            "lead-final: worker stream synthesized",
        ),
    );
    let worker = worker_scenario(
        &world,
        streaming_worker_steps(&release_thought, &release_tool),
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
    type_prompt(&pty, "stream worker").await?;
    wait_screen(&pty, "Worker · helper · running", 8).await?;
    open_worker(&pty).await?;
    wait_screen(&pty, "WORKER_STREAM_ALPHA", 5).await?;
    assert_screen_absent(&pty, "WORKER_STREAM_BETA");
    close_worker(&pty).await?;
    assert_conversation_without_progress(&pty, "running");

    std::fs::write(&release_thought, "release")?;
    wait_screen(&pty, "run shell", 8).await?;
    settle(300).await;
    assert_conversation_without_progress(&pty, "running");
    open_worker(&pty).await?;
    for shown in [
        "WORKER_STREAM_BETA",
        "WORKER_TOOL_COMMAND",
        "WORKER_TOOL_OUTPUT_04",
    ] {
        wait_screen(&pty, shown, 5).await?;
    }
    assert_screen_absent(&pty, "WORKER_TOOL_OUTPUT_05");
    close_worker(&pty).await?;

    std::fs::write(&release_tool, "release")?;
    wait_screen(&pty, "lead-final: worker stream synthesized", 10).await?;
    assert_conversation_without_progress(&pty, "done");
    open_worker(&pty).await?;
    for shown in [
        "WORKER_WARNING",
        "WORKER_STREAM_ALPHA",
        "worker-thought-end-a",
    ] {
        wait_screen(&pty, shown, 5).await?;
    }
    pty.write(END)?;
    for shown in [
        "▸ ✓ $ cargo test WORKER_TOOL_COMMAND -- --exact  8 lines",
        "parser.rs    42 lines",
    ] {
        wait_screen(&pty, shown, 5).await?;
    }
    assert_tool_opens_with_the_keyboard(&pty).await?;
    assert_worker_opens_from_the_conversation(&pty).await?;
    exit_success(pty, "worker streaming tools TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
