use super::support::*;

const FULL_PATH: &str =
    "/home/junxiaoliao/.gemini/antigravity-cli/mcp/acpc-subagents/instructions.md";
const SHORT_TITLE: &str = "File ../.gemini/antigravity-cli/mcp/acpc-…ns.md";
const RELATIVE_FULL: &str = "/workspace/repo/src/parser/quoted.rs";
const RELATIVE_TITLE: &str = "Read ../src/parser/quoted.rs";

fn dedup_scenario(world: &AcpcWorld) -> Scenario {
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![PromptScript {
        expect_text: Some("check paths".into()),
        ack: None,
        steps: vec![
            Step::Update {
                update: json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "ellipsized-read",
                    "title": SHORT_TITLE,
                    "kind": "read",
                    "status": "completed",
                    "rawInput": {"path": FULL_PATH},
                    "locations": [{"path": FULL_PATH}],
                    "content": [
                        {"type": "content", "content": {"type": "text", "text": "only one line"}},
                    ],
                }),
            },
            Step::Update {
                update: json!({
                    "sessionUpdate": "tool_call",
                    "toolCallId": "relative-read",
                    "title": RELATIVE_TITLE,
                    "kind": "read",
                    "status": "completed",
                    "rawInput": {"path": RELATIVE_FULL, "limit": 20},
                    "locations": [{"path": RELATIVE_FULL}],
                    "content": [
                        {"type": "content", "content": {"type": "text", "text": "line a\nline b"}},
                    ],
                }),
            },
            text("paths checked"),
            finish(),
        ],
    }];
    scenario
}

#[tokio::test]
async fn shortened_and_relative_tool_paths_are_not_duplicated() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = dedup_scenario(&world);
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui_with_rows(&world, 36)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "check paths").await?;
    wait_screen(&pty, "paths checked", 8).await?;
    wait_screen(&pty, COMPOSER, 8).await?;

    let screen = pty.screen_text();
    assert!(
        screen.contains(SHORT_TITLE),
        "shortened title missing:\n{screen}"
    );
    assert!(
        !screen.contains(FULL_PATH),
        "full path was duplicated beside ellipsized title:\n{screen}"
    );
    assert!(
        screen.contains(RELATIVE_TITLE),
        "relative title missing:\n{screen}"
    );
    assert!(
        !screen.contains(RELATIVE_FULL),
        "full path was duplicated beside relative title:\n{screen}"
    );

    let first_row = screen_row(&screen, "acpc-…ns.md")?;
    pty.write(&mouse_click(4, first_row))?;
    wait_screen(&pty, "only one line", 4).await?;
    let expanded = pty.screen_text();
    assert!(
        !expanded.contains(FULL_PATH),
        "redundant path argument was shown on expanded ellipsized card:\n{expanded}"
    );

    let second_row = screen_row(&expanded, "quoted.rs")?;
    pty.write(&mouse_click(4, second_row))?;
    wait_screen(&pty, "limit: 20", 4).await?;
    let expanded_rel = pty.screen_text();
    assert!(
        !expanded_rel.contains(RELATIVE_FULL),
        "redundant path argument was shown on expanded relative card:\n{expanded_rel}"
    );
    exit_success(pty, "tool path dedup TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
