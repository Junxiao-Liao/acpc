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

fn live_thinking_row(screen: &str) -> anyhow::Result<u16> {
    screen
        .lines()
        .position(|line| line.contains("▸ Thinking") && line.contains('…'))
        .map(|index| index as u16 + 1)
        .ok_or_else(|| anyhow::anyhow!("missing live worker thinking header:\n{screen}"))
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
        worker_usage(),
        text("worker-stream-done(model-beta): ok\nparser.rs\t42 lines"),
        finish(),
    ]
}

async fn assert_inspector_keeps_tool_details(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(ALT_WORKERS)?;
    wait_screen(pty, "Workers · focused", 5).await?;
    pty.write(ENTER)?;
    wait_screen(pty, "Live activity", 5).await?;
    for marker in [
        "WORKER_STREAM_ALPHA",
        "worker-thought-end-a",
        "$ cargo test WORKER_TOOL_COMMAND -- --exact",
        "exit 0",
        "worker-out-end-",
        "parser.rs    42 lines",
    ] {
        wait_screen(pty, marker, 5).await?;
    }
    let screen = pty.screen_text();
    assert!(
        (1..=8).any(|index| screen.contains(format!("WORKER_TOOL_OUTPUT_{index:02}").as_str())),
        "worker inspector omitted the tool output preview:\n{screen}"
    );
    Ok(())
}

#[tokio::test]
async fn worker_thinking_streams_incrementally_and_tools_keep_exact_details() -> anyhow::Result<()>
{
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
    wait_screen(&pty, "▸ Thinking", 8).await?;
    settle(200).await;
    let screen = pty.screen_text();
    let row = live_thinking_row(&screen)?;
    let header = screen.lines().nth(row as usize - 1).unwrap_or_default();
    assert!(
        header.contains("(1 line)") && header.contains("helper"),
        "live worker thought used the wrong summary or actor: {header:?}\n{screen}"
    );
    assert!(
        !screen.contains("WORKER_STREAM_ALPHA"),
        "collapsed live worker thought leaked its body:\n{screen}"
    );
    let click_col = header
        .find("▸ Thinking")
        .map(|index| header[..index].chars().count() as u16 + 1)
        .context("live worker thinking glyph missing")?;
    pty.write(&mouse_click(click_col, row))?;
    wait_screen(&pty, "WORKER_STREAM_ALPHA", 5).await?;
    acpc_e2e::tui_support::assert_screen_absent(&pty, "lead-final:");
    std::fs::write(&release_thought, "release")?;
    wait_screen(&pty, "WORKER_STREAM_BETA", 8).await?;
    acpc_e2e::tui_support::assert_screen_absent(&pty, "lead-final:");

    wait_screen(&pty, "WORKER_TOOL_COMMAND", 8).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "running");
    acpc_e2e::tui_support::assert_screen(&pty, "WORKER_TOOL_OUTPUT_01");
    acpc_e2e::tui_support::assert_screen_absent(&pty, "WORKER_TOOL_OUTPUT_05");
    acpc_e2e::tui_support::assert_screen_absent(&pty, "lead-final:");
    std::fs::write(&release_tool, "release")?;
    wait_screen(&pty, "WORKER_TOOL_OUTPUT_08", 8).await?;
    wait_screen(&pty, "lead-final: worker stream synthesized", 10).await?;
    acpc_e2e::tui_support::assert_screen(&pty, "WORKER_STREAM_BETA");
    let screen = pty.screen_text();
    let thought_header = screen
        .lines()
        .find(|line| line.contains("▾ Thought"))
        .unwrap_or_else(|| panic!("expanded worker thought header missing:\n{screen}"));
    assert!(
        thought_header.contains("helper"),
        "multi-tier worker thought header omitted its actor: {thought_header:?}\n{screen}"
    );
    assert!(
        (1..=8).any(|index| screen.contains(format!("WORKER_TOOL_OUTPUT_{index:02}").as_str())),
        "worker tool output preview missing from transcript:\n{screen}"
    );

    assert_inspector_keeps_tool_details(&pty).await?;
    exit_success(pty, "worker streaming tools TUI").await?;
    assert_logs_clean(&world, &["lead", "worker"]);
    Ok(())
}
