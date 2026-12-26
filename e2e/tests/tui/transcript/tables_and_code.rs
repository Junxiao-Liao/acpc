use super::support::*;

const ANSWER: &str = "\
| File | Change |\n|---|---|\n\
| src/arguments/quoted_argument_parser.rs | keep the text between quotes together |\n\n\
```rust\nfn main() {\n    println!(\"hello\");\n}\n```\n";

#[tokio::test]
async fn a_narrow_table_keeps_words_whole_and_code_has_a_fitting_frame() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text(ANSWER), finish()],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &["--data-dir".into(), world.data_dir.display().to_string()],
        &[],
        &world.workspace,
        60,
        24,
    )?;
    wait_screen(&pty, "Type a message", 10).await?;
    type_line(&pty, "go").await?;
    wait_screen(&pty, "└─", 10).await?;
    let screen = pty.screen_text();
    let rows: Vec<&str> = screen.lines().map(str::trim_end).collect();
    let row_of = |needle: &str| {
        rows.iter()
            .position(|row| row.contains(needle))
            .unwrap_or_else(|| panic!("no {needle:?} in\n{screen}"))
    };
    row_of("src/arguments/quoted_argument_parser.rs │ keep");
    let header = row_of("┌─ rust");
    assert!(
        rows[header - 1].is_empty() && !rows[header - 2].is_empty(),
        "one empty row between table and code:\n{screen}"
    );
    let widest = rows[row_of("println!")].chars().count();
    assert_eq!(rows[row_of("└─")].chars().count(), widest, "{screen}");
    exit_success(pty, "table and code TUI").await?;
    Ok(())
}
