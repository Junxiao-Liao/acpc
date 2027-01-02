use super::support::*;

const NARROW: u16 = 40;
const WIDE: u16 = 60;
const NEW_LINE: &str = "\x1b\r";
const TEXT_START: &str = "\x1b[1;5H";
const TEXT_END: &str = "\x1b[1;5F";
const UNDO: &str = "\x1a";
const UP_KEY: &str = "\x1b[A";
const DOWN_KEY: &str = "\x1b[B";
const LEFT_KEY: &str = "\x1b[D";
const RIGHT_KEY: &str = "\x1b[C";

async fn typed_mark_lands_at(
    pty: &PtySessionHandle,
    keys: &str,
    expected: &str,
) -> anyhow::Result<()> {
    pty.write_str(keys)?;
    pty.write_str("X")?;
    wait_screen(pty, expected, 5).await?;
    pty.write_str(UNDO)?;
    wait_screen_clear(pty, &[expected], 5).await
}

async fn replace_draft(pty: &PtySessionHandle, draft: &str) -> anyhow::Result<()> {
    pty.write_str(TEXT_END)?;
    pty.write_str(&"\x7f".repeat(130))?;
    wait_screen(pty, "Type a message", 5).await?;
    pty.write_str(draft)
}

fn three_rows_of_words() -> String {
    format!(
        "{} {} {} {} {}",
        "a".repeat(20),
        "b".repeat(16),
        "c".repeat(20),
        "d".repeat(16),
        "e".repeat(10)
    )
}

async fn moves_through_rows_wrapped_at_words(pty: &PtySessionHandle) -> anyhow::Result<()> {
    replace_draft(pty, &three_rows_of_words()).await?;
    let in_second_row = format!("{}X{}", "c".repeat(10), "c".repeat(10));
    let in_first_row = format!("{}X{}", "a".repeat(10), "a".repeat(10));
    typed_mark_lands_at(pty, UP_KEY, &in_second_row).await?;
    typed_mark_lands_at(pty, UP_KEY, &in_first_row).await?;
    typed_mark_lands_at(pty, DOWN_KEY, &in_second_row).await?;

    let to_second_row_start = format!("{TEXT_START}{}", RIGHT_KEY.repeat(38));
    typed_mark_lands_at(pty, &to_second_row_start, &format!("X{}", "c".repeat(20))).await?;
    typed_mark_lands_at(pty, UP_KEY, &format!("▸ X{}", "a".repeat(20))).await?;
    typed_mark_lands_at(pty, &DOWN_KEY.repeat(2), &format!("  X{}", "e".repeat(10))).await
}

async fn passes_full_rows_without_spaces(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let rows = ["k", "l", "m"].map(|letter| letter.repeat(37));
    replace_draft(pty, &rows.concat()).await?;
    pty.write_str(&UP_KEY.repeat(2))?;
    typed_mark_lands_at(pty, "", &format!("{}X", "k".repeat(36))).await?;
    pty.write_str(TEXT_END)?;
    typed_mark_lands_at(
        pty,
        &format!("{}{}", UP_KEY.repeat(2), DOWN_KEY.repeat(2)),
        "\n  X",
    )
    .await
}

async fn keeps_the_wanted_column_through_a_short_row(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let draft = format!(
        "{} {} sss{NEW_LINE}{}",
        "p".repeat(20),
        "q".repeat(16),
        "r".repeat(20)
    );
    replace_draft(pty, &draft).await?;
    typed_mark_lands_at(pty, &format!("{}{UP_KEY}", LEFT_KEY.repeat(5)), "sssX").await?;
    pty.write_str(TEXT_END)?;
    typed_mark_lands_at(
        pty,
        &format!("{}{}", LEFT_KEY.repeat(5), UP_KEY.repeat(2)),
        &format!("{}X{}", "p".repeat(15), "p".repeat(5)),
    )
    .await?;
    typed_mark_lands_at(
        pty,
        &DOWN_KEY.repeat(2),
        &format!("{}X{}", "r".repeat(15), "r".repeat(5)),
    )
    .await
}

async fn measures_wide_characters_and_pastes_as_drawn(
    pty: &PtySessionHandle,
) -> anyhow::Result<()> {
    let wide = format!("{}{}vwxyz", "漢".repeat(18), "字".repeat(18));
    replace_draft(pty, &wide).await?;
    typed_mark_lands_at(pty, UP_KEY, "字字X字").await?;

    let pasted = ["pasted"; 12].join("\n");
    let around_paste = format!("zz\x1b[200~{pasted}\x1b[201~yyyyy {}", "w".repeat(30));
    replace_draft(pty, &around_paste).await?;
    typed_mark_lands_at(
        pty,
        &format!("{}{UP_KEY}", LEFT_KEY.repeat(15)),
        "zz[Pasted 12 lines]Xyyyyy",
    )
    .await
}

async fn keeps_eol_character_visible_beside_cursor(pty: &PtySessionHandle) -> anyhow::Result<()> {
    let edge = format!("{}`", "z".repeat(36));
    replace_draft(pty, &edge).await?;
    wait_screen(pty, &format!("▸ {}`", "z".repeat(36)), 5).await?;
    pty.write_str("s")?;
    wait_screen(pty, "  s", 5).await?;
    assert_screen(pty, &format!("▸ {}`", "z".repeat(36)));
    Ok(())
}

async fn recalls_messages_only_beyond_the_outer_rows(pty: &PtySessionHandle) -> anyhow::Result<()> {
    replace_draft(pty, &three_rows_of_words()).await?;
    let in_first_row = format!("{}X{}", "a".repeat(10), "a".repeat(10));
    typed_mark_lands_at(pty, &UP_KEY.repeat(2), &in_first_row).await?;
    assert_screen(pty, &"e".repeat(10));
    pty.write_str(UP_KEY)?;
    wait_screen(pty, "▸ an earlier message", 5).await?;
    pty.write_str(DOWN_KEY)?;
    wait_screen(pty, &"e".repeat(10), 5).await
}

async fn follows_the_rows_of_a_resized_terminal(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.resize(WIDE, ROWS)?;
    wait_screen(pty, &format!("{} {}", "d".repeat(16), "e".repeat(10)), 5).await?;
    typed_mark_lands_at(pty, UP_KEY, &format!("{}X", "b".repeat(16))).await
}

#[tokio::test]
async fn up_and_down_follow_the_drawn_rows() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = pty_mock_scenario(&world.fixture_log);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("first answer"), finish()],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    send_and_wait_for_the_end(&pty, "an earlier message", "first answer").await?;
    pty.resize(NARROW, ROWS)?;
    wait_screen(&pty, "/help", 5).await?;

    moves_through_rows_wrapped_at_words(&pty).await?;
    passes_full_rows_without_spaces(&pty).await?;
    keeps_the_wanted_column_through_a_short_row(&pty).await?;
    measures_wide_characters_and_pastes_as_drawn(&pty).await?;
    keeps_eol_character_visible_beside_cursor(&pty).await?;
    recalls_messages_only_beyond_the_outer_rows(&pty).await?;
    follows_the_rows_of_a_resized_terminal(&pty).await?;

    exit_success(pty, "drawn rows TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
