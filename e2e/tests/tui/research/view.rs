use super::support::*;

const BODY: &str = "It is 330 metres tall [p1].\n\n## Building\n\nIt was finished in 1889 [p1].";
const REASON: &str = "no year there";

async fn finished_research(world: &AcpcWorld) {
    let mut agent = attachable(world);
    checker(&mut agent, &format!("1 yes\n2 no: {REASON}"));
    let mut lead = reporting_lead(BODY);
    lead.push(script(vec![publish(BODY), finish()]));
    research_lead(&mut agent, lead);
    researcher(&mut agent, WORKER_QUESTION, finding_researcher());
    world.seed_fake_harness("lead", &agent);
    let completed = research(world, &["--allow-web"]).await;
    assert!(completed.success(), "{}", completed.stderr);
}

async fn read_every_pane(pty: &PtySessionHandle) -> anyhow::Result<()> {
    wait_screen(pty, "✓ Height of the tower", 10).await?;
    for part in [
        "It is 330 metres tall [1].",
        "1 source · 0:",
        "1 of 2 citations not supported",
        "Enter opens the report",
    ] {
        assert_screen(pty, part);
    }

    assert_screen_absent(pty, "worker-1");

    pty.write(ENTER)?;
    wait_screen(pty, "Deep research", 5).await?;
    for part in ["Report", "Sources 1", "Activity 1", "Building"] {
        assert_screen(pty, part);
    }
    assert_screen(pty, "It was finished in 1889 [1!].");
    pty.write(END)?;
    wait_screen(pty, "checked by lead", 5).await?;
    assert_screen(pty, "not supported by its source");

    pty.write(RIGHT)?;
    wait_screen(pty, "Enter passages", 5).await?;
    assert_screen(pty, "▸ 1  The tower");
    assert_screen(pty, PAGE);
    assert_screen_absent(pty, FACT);
    pty.write(ENTER)?;
    wait_screen(pty, FACT, 5).await?;
    assert_screen(pty, "✓ supports the report");
    assert_screen(pty, "! does not support the report");
    assert_screen(pty, REASON);
    click_text(pty, "The tower")?;
    wait_screen_clear(pty, &[FACT], 5).await?;

    pty.write(RIGHT)?;
    wait_screen(pty, "✓ How is it measured?", 5).await?;
    assert_screen(pty, "worker-1  https");
    pty.write(RIGHT)?;
    click_text(pty, "Report")?;
    wait_screen(pty, "Height of the tower", 5).await?;
    pty.write(ESC)?;
    wait_screen(pty, "Enter opens the report", 5).await
}

#[tokio::test]
async fn a_finished_research_is_readable_in_every_terminal() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    finished_research(&world).await;
    let without_colors: &[(&str, &str)] = &[("NO_COLOR", "1")];
    for (size, env) in [
        ((120, 36), &[] as &[_]),
        ((60, 20), &[]),
        ((60, 20), without_colors),
    ] {
        let pty = spawn_tui(&world, size, &["--continue"], env)?;
        read_every_pane(&pty).await?;
        close(&world, pty).await?;
    }
    let pty = spawn_tui(&world, (120, 36), &["--continue"], &[])?;
    wait_screen(&pty, "Enter opens the report", 10).await?;
    send(&pty, "/theme light").await?;
    settle(300).await;
    read_every_pane(&pty).await?;
    close(&world, pty).await
}

#[tokio::test]
async fn full_detail_shows_the_report_in_the_conversation() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    finished_research(&world).await;
    let pty = spawn_tui(&world, (120, 36), &["--continue"], &[])?;
    wait_screen(&pty, "Enter opens the report", 10).await?;
    assert_screen_absent(&pty, "It was finished in 1889");
    pty.write(b"\x0f")?;
    wait_screen(&pty, "It was finished in 1889 [1!].", 5).await?;
    pty.write(b"\x0f")?;
    wait_screen(&pty, "Enter opens the report", 5).await?;

    send(&pty, "/copy last").await?;
    let copied = pty.wait_for_clipboard(0).await?;
    assert!(copied.contains("It was finished in 1889 [1!]."), "{copied}");
    close(&world, pty).await
}
