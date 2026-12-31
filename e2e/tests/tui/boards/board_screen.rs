use super::support::*;

const TYPED: &str = "use the second port";

fn two_workers(world: &AcpcWorld) -> Vec<(&'static str, Vec<Step>)> {
    let usage = |used: u64, amount: f64| Step::Usage {
        used,
        size: 200_000,
        cost: Some(CostSpec {
            amount,
            currency: "USD".into(),
        }),
    };
    let alpha = vec![
        usage(12_000, 0.25),
        post("the port is **4000**", &[]),
        wait_file(&world.path("alpha-reads")),
        call("read_board", json!({"after": 0}), "alpha_read"),
        text("alpha report"),
        finish(),
    ];
    let beta = vec![
        usage(8_000, 0.5),
        wait_file(&world.path("beta-posts")),
        post("is it free?", &["alpha", "lead"]),
        wait_file(&world.path("beta-ends")),
        text("beta report"),
        finish(),
    ];
    vec![("alpha", alpha), ("beta", beta)]
}

#[tokio::test]
async fn the_board_is_opened_above_its_members_and_follows_new_posts() -> anyhow::Result<()> {
    for size in [(120, 36), (60, 20)] {
        let world = AcpcWorld::new();
        seed_swarm(&world, two_workers(&world));
        let pty = open_tui(&world, size, &WITH_WORKERS).await?;
        send(&pty, "/swarm find the port").await?;
        wait_screen(&pty, "Swarm · 2 workers · 1 post", 20).await?;
        assert_screen_absent(&pty, "the port is");
        let screen = pty.screen_text();
        let pane = screen.rfind("Swarm").expect("board in the workers pane");
        assert!(screen[pane..].contains("1 post"), "{screen}");
        open_first_board(&pty).await?;
        wait_screen(&pty, "0.75 USD", 10).await?;
        assert_screen(
            &pty,
            "2 workers · 1 post · 20000 tokens in context · 0.75 USD",
        );
        assert_screen(&pty, "  alpha");
        assert_screen(&pty, "the port is 4000");
        signal(&world, "beta-posts")?;
        wait_screen(&pty, "is it free?", 10).await?;
        assert_screen(&pty, "beta → alpha, Lead");
        assert_screen(&pty, "2 posts");
        pty.write(ESC)?;
        wait_screen(&pty, "Swarm · 2 workers · 2 posts", 10).await?;
        assert_screen(&pty, "Enter details");
        let lines = pty.screen_text();
        assert_eq!(lines.matches("Swarm · ").count(), 1, "{lines}");
        for name in ["alpha-reads", "beta-ends"] {
            signal(&world, name)?;
        }
        close(&world, pty).await?;
    }
    Ok(())
}

#[tokio::test]
async fn the_user_posts_to_everyone_or_to_one_member() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_swarm(&world, two_workers(&world));
    let pty = open_tui(&world, (60, 20), &WITH_WORKERS).await?;
    send(&pty, "/swarm find the port").await?;
    wait_screen(&pty, "Swarm · 2 workers · 1 post", 20).await?;
    open_first_board(&pty).await?;
    assert_screen(&pty, "To everyone · when they read the board");
    send(&pty, "I look on").await?;
    wait_screen(&pty, "  You", 10).await?;
    assert_screen(&pty, "I look on");
    pty.write(UP)?;
    wait_screen(&pty, "‹ everyone", 10).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "‹ Lead", 10).await?;
    pty.write(RIGHT)?;
    wait_screen(&pty, "‹ alpha · at once ›", 10).await?;
    pty.write(DOWN)?;
    pty.write_str(TYPED)?;
    wait_screen(&pty, TYPED, 10).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Enter details", 10).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "To alpha · at once", 10).await?;
    assert_screen(&pty, TYPED);
    pty.write(ENTER)?;
    wait_screen(&pty, "You → alpha", 10).await?;
    wait_screen(&pty, "Write to the board", 10).await?;
    signal(&world, "alpha-reads")?;
    wait_screen(&pty, "To alpha · not working now", 20).await?;
    let read = std::fs::read_to_string(world.path("worker.jsonl"))?;
    assert!(read.contains(TYPED) && read.contains("I look on"), "{read}");
    send(&pty, "too late").await?;
    wait_screen(&pty, "alpha not working now · the post stays", 10).await?;
    wait_screen(&pty, "Write to the board", 10).await?;
    let too_long = "x ".repeat(1100);
    pty.write_str(&format!("\x1b[200~{too_long}\x1b[201~"))?;
    wait_screen_clear(&pty, &["Write to the board"], 10).await?;
    settle(300).await;
    pty.write(ENTER)?;
    wait_screen(&pty, "at most 2048 bytes", 10).await?;
    assert_screen_absent(&pty, "Write to the board");
    pty.write(ESC)?;
    wait_screen(&pty, "Enter details", 10).await?;
    signal(&world, "beta-ends")?;
    signal(&world, "beta-posts")?;
    close(&world, pty).await
}

#[tokio::test]
async fn a_click_opens_the_board_and_the_pages_scroll() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let posts = (1..=12).map(|number| post(&format!("finding {number} here"), &[]));
    let steps = posts
        .chain([wait_file(&world.path("alpha-ends")), text("done"), finish()])
        .collect();
    seed_swarm(&world, vec![("alpha", steps)]);
    let pty = open_tui(&world, (60, 20), &WITH_WORKERS).await?;
    send(&pty, "/swarm look around").await?;
    wait_screen(&pty, "Swarm · 1 worker · 12 posts", 30).await?;
    click_text(&pty, "Swarm · 1 worker")?;
    wait_screen(&pty, "finding 12 here", 10).await?;
    assert_screen_absent(&pty, "finding 1 here");
    for _ in 0..6 {
        pty.write(b"\x1b[5~")?;
    }
    wait_screen(&pty, "finding 1 here", 10).await?;
    assert_screen_absent(&pty, "finding 12 here");
    pty.write(ESC)?;
    wait_screen(&pty, "Enter details", 10).await?;
    signal(&world, "alpha-ends")?;
    close(&world, pty).await
}
