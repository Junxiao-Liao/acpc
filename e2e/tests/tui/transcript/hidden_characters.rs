use super::support::*;

const HIDDEN: [char; 6] = [
    '\u{202e}', '\u{202c}', '\u{2066}', '\u{2069}', '\u{200b}', '\u{2028}',
];
const ANSWER: &str = "Open photo\u{202e}gnp\u{202c}.exe \u{2066}now\u{2069} or\u{200b} later \u{1f468}\u{200d}\u{1f4bb} done\u{2028} 1\u{fe0f}\u{20e3} first";

fn hidden_scenario(world: &AcpcWorld) -> Scenario {
    let tool_call = |id: &str, title: &str, input: serde_json::Value| Step::Update {
        update: json!({
            "sessionUpdate": "tool_call",
            "toolCallId": id,
            "title": title,
            "kind": "execute",
            "status": "completed",
            "rawInput": input,
        }),
    };
    let mut scenario = pty_mock_scenario(world);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            tool_call("page", "Read \u{202e}egap\u{202c} title", json!({})),
            tool_call(
                "command",
                "run",
                json!({"command": "rm \u{202e}fr-\u{202c} 1\u{fe0f}build"}),
            ),
            text(ANSWER),
            finish(),
        ],
    }];
    scenario
}

fn assert_nothing_hidden(output: &str) {
    for character in HIDDEN {
        assert!(
            !output.contains(character),
            "{} reached the terminal:\n{output:?}",
            character.escape_unicode()
        );
    }
}

#[tokio::test]
async fn hidden_characters_do_not_reach_the_screen() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &hidden_scenario(&world));
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_line(&pty, "go").await?;
    wait_screen(&pty, "Open photognp.exe now or later", 10).await?;
    assert_screen(&pty, "Read egap title");
    assert_screen(&pty, r"$ rm \u{202e}fr-\u{202c} 1\u{fe0f}build");
    let output = String::from_utf8_lossy(&pty.captured_output()).into_owned();
    let keycap = if cfg!(windows) {
        "1\u{fe0f}"
    } else {
        "1\u{fe0f}\u{20e3}"
    };
    assert!(output.contains(keycap), "the keycap is broken:\n{output:?}");
    assert_nothing_hidden(&output);
    exit_success(pty, "hidden character TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn hidden_characters_do_not_reach_a_printed_answer() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &hidden_scenario(&world));
    let completed = world.prompt("main", "go").await;
    assert!(completed.success(), "{completed:?}");
    assert_nothing_hidden(&completed.stdout);
    assert!(
        completed.stdout.contains(
            "Open photognp.exe now or later \u{1f468}\u{200d}\u{1f4bb} done 1\u{fe0f}\u{20e3} first"
        ),
        "{completed:?}"
    );
    world.assert_clean_fixture();
    Ok(())
}
