use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{FakeVersion, PromptScript, finish, text};
use acpc_e2e::pty::PtySession;
use acpc_e2e::resolve_acpc_bin;
use unicode_width::UnicodeWidthStr;

#[tokio::test]
async fn transcript_copy_matches_mouse_columns_and_keeps_tabs() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    let answer = concat!(
        "- \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}\u{200d}\u{1f466} family EMOJI_TARGET\n",
        "- cafe\u{0301} COMBINING_TARGET\n",
        "- `a\tb` TAB_TARGET\n",
        "- [labeltext](https://example.invalid) LINK_TARGET\n\n",
        "| Description | Value |\n| --- | --- |\n| alpha\u{4f60} | x9 |\n",
    );
    scenario.prompts = vec![PromptScript {
        expect_text: Some("copy fixture".into()),
        ack: None,
        steps: vec![text(answer), finish()],
    }];
    world.seed_fake_harness("copy", &scenario);
    let pty = PtySession::spawn_sized(
        resolve_acpc_bin().to_string_lossy().as_ref(),
        &[
            "--cwd".into(),
            world.workspace.display().to_string(),
            "--data-dir".into(),
            world.data_dir.display().to_string(),
        ],
        &[],
        &world.workspace,
        100,
        32,
    )?;
    pty.wait_for_text("Type a message", 10).await?;
    pty.write_str("copy fixture\r")?;
    pty.wait_for_text("x9", 10).await?;
    for (displayed, expected) in [
        ("EMOJI_TARGET", "EMOJI_TARGET"),
        ("COMBINING_TARGET", "COMBINING_TARGET"),
        ("a    b", "a\tb"),
        ("labeltext", "labeltext"),
        ("alpha\u{4f60}", "alpha\u{4f60}"),
    ] {
        let screen = pty.screen_text();
        let (row, start) = screen
            .lines()
            .enumerate()
            .find_map(|(row, line)| {
                line.find(displayed)
                    .map(|byte| (row + 1, line[..byte].width() + 1))
            })
            .unwrap_or_else(|| panic!("missing {displayed:?}:\n{screen}"));
        let end = start + displayed.width();
        let previous = pty.clipboard_decoded().len();
        pty.write_str(&format!(
            "\x1b[<0;{start};{row}M\x1b[<32;{end};{row}M\x1b[<0;{end};{row}m"
        ))?;
        assert_eq!(
            pty.wait_for_clipboard(previous).await?,
            expected,
            "copy of {displayed:?}"
        );
    }
    pty.write(b"\x1b[27u\x03")?;
    pty.wait_for_text("Press Ctrl+C again to exit.", 5).await?;
    pty.write(b"\x03")?;
    assert!(pty.wait_exit(5).await?.status.success());
    world.assert_clean_fixture();
    Ok(())
}
