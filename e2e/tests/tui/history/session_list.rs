use super::support::*;

const HOUR_MS: i64 = 3_600_000;

struct Seeded<'a> {
    title: &'a str,
    folder: String,
    created_hours_ago: i64,
    active_hours_ago: i64,
}

async fn seed(world: &AcpcWorld, seeded: &Seeded<'_>) -> anyhow::Result<()> {
    let id = Uuid::new_v4().to_string();
    let turn_id = Uuid::new_v4().to_string();
    let answer = format!("answer to {}", seeded.title);
    let events = vec![
        json!({"kind": "session_created"}),
        json!({
            "kind": "harness_bound",
            "harness_id": "main",
            "native_session_id": "sess-single",
            "cwd": seeded.folder,
        }),
        json!({"kind": "prompt_submitted", "text": seeded.title, "turn_id": turn_id}),
        agent_update(&json!({
            "sessionUpdate": "agent_message_chunk",
            "content": {"type": "text", "text": answer},
        })),
        json!({"kind": "prompt_finished", "turn_id": turn_id}),
    ];
    let created = now_ms() - seeded.created_hours_ago * HOUR_MS;
    insert_seed(&world.data_dir, &id, &seeded.folder, created, events).await?;
    acpc_e2e::db_fixtures::connect(&world.data_dir)
        .await?
        .execute(
            "UPDATE sessions SET last_activity_ms = ? WHERE logical_session_id = ?",
            (now_ms() - seeded.active_hours_ago * HOUR_MS, id),
        )
        .await?;
    Ok(())
}

async fn seed_all(world: &AcpcWorld) -> anyhow::Result<()> {
    let here = canonical_workspace(world);
    for seeded in [
        Seeded {
            title: "begun long ago",
            folder: here.clone(),
            created_hours_ago: 80,
            active_hours_ago: 3,
        },
        Seeded {
            title: "begun yesterday",
            folder: here,
            created_hours_ago: 26,
            active_hours_ago: 25,
        },
        Seeded {
            title: "other folder",
            folder: "/srv/projects/parser".into(),
            created_hours_ago: 200,
            active_hours_ago: 100,
        },
        Seeded {
            title: "top folder",
            folder: "/".into(),
            created_hours_ago: 200,
            active_hours_ago: 120,
        },
    ] {
        seed(world, &seeded).await?;
    }
    Ok(())
}

#[tokio::test]
async fn sessions_stand_in_the_order_of_their_last_activity() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    seed_all(&world).await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "begun yesterday", 10).await?;
    let screen = pty.screen_text();
    let row = |title: &str| {
        screen
            .lines()
            .position(|line| line.contains(title))
            .unwrap_or_else(|| panic!("{title}:\n{screen}"))
    };
    let rows = ["begun long ago", "begun yesterday", "other folder"].map(row);
    assert!(rows.is_sorted(), "{screen}");
    for (title, detail) in [
        ("begun long ago", "3 h ago"),
        ("begun yesterday", "1 d ago"),
        ("other folder", "projects/parser"),
        ("top folder", "main · / · 5 d ago"),
    ] {
        let line = screen.lines().nth(row(title)).unwrap_or_default();
        assert!(line.contains(detail), "{detail}: {line}\n{screen}");
    }
    wait_for_marked_row(&pty, "begun long ago").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answer to begun long ago", 10).await?;
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "main · open", 10).await?;
    wait_for_marked_row(&pty, "begun yesterday").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answer to begun yesterday", 10).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn a_pasted_title_finds_its_session() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    seed_all(&world).await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "begun yesterday", 10).await?;
    pty.write_str("\u{1b}[200~begun yesterday\n\u{1b}[201~")?;
    wait_screen_clear(&pty, &["begun long ago", "other folder"], 5).await?;
    wait_for_marked_row(&pty, "begun yesterday").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answer to begun yesterday", 10).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn continue_opens_the_session_that_was_used_last() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    seed_all(&world).await?;
    let pty = spawn_tui(&world, &["--continue"])?;
    wait_screen(&pty, "answer to begun long ago", 10).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn a_chosen_session_stays_chosen_when_the_list_is_renewed() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &echo_scenario(&world));
    seed_all(&world).await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("begun just now\r")?;
    wait_screen(&pty, "echo(model-alpha): begun just now", 10).await?;
    pty.write_str("/resume\r\u{1b}[B")?;
    wait_until_screen(&pty, "the renewed list with the chosen session", |screen| {
        let is_chosen = |line: &str| line.trim_start().starts_with("▸ begun yesterday");
        screen.contains("main · open") && screen.lines().any(is_chosen)
    })
    .await?;
    pty.write(ESC)?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

#[tokio::test]
async fn every_session_is_found_however_many_there_are() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    let folder = canonical_workspace(&world);
    let long_title = "a long first message ".repeat(12);
    for number in 0..150 {
        let title = match number {
            0 => "the very first one".to_owned(),
            1 => long_title.clone(),
            _ => format!("number {number}"),
        };
        let seeded = Seeded {
            title: &title,
            folder: folder.clone(),
            created_hours_ago: 1_000 - number,
            active_hours_ago: 1_000 - number,
        };
        seed(&world, &seeded).await?;
    }
    let listed = world.run(&["sessions"], 15).await;
    assert_eq!(listed.stdout.lines().count(), 150, "{}", listed.stdout);
    let shortened = "a long first message ".repeat(9) + "a long…";
    assert!(listed.stdout.contains(&shortened), "{}", listed.stdout);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("/resume\r")?;
    wait_screen(&pty, "number 149", 10).await?;
    pty.write_str("very first")?;
    wait_for_marked_row(&pty, "the very first one").await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answer to the very first one", 10).await?;
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}

async fn refuse_the_question_after_enter(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(ENTER)?;
    pty.write_str("n")?;
    wait_screen_clear(pty, &["Delete session begun long ago?"], 5).await?;
    assert_screen(pty, "begun long ago");
    assert_screen_absent(pty, "Deleted session");
    Ok(())
}

#[tokio::test]
async fn deleting_inactive_and_active_sessions_requires_y() -> anyhow::Result<()> {
    const DELETE_KEY: &[u8] = b"\x1b[3~";
    const CTRL_D: &[u8] = b"\x04";
    let world = AcpcWorld::new();
    world.seed_fake_harness("main", &resume_scenario(&world));
    seed_all(&world).await?;
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;

    pty.write_str("/resume\r")?;
    wait_screen(&pty, "begun yesterday", 10).await?;
    wait_for_marked_row(&pty, "begun long ago").await?;
    wait_screen(&pty, "Del delete", 5).await?;
    pty.write(DELETE_KEY)?;
    wait_screen(&pty, "Delete session begun long ago?", 5).await?;
    wait_screen(&pty, "y delete · n/Esc cancel", 5).await?;
    refuse_the_question_after_enter(&pty).await?;

    pty.write_str("long ago")?;
    wait_screen(&pty, "Ctrl+D delete", 5).await?;
    pty.write(CTRL_D)?;
    wait_screen(&pty, "Delete session begun long ago?", 5).await?;
    refuse_the_question_after_enter(&pty).await?;
    pty.write(CTRL_D)?;
    wait_screen(&pty, "Delete session begun long ago?", 5).await?;
    pty.write_str("y")?;
    wait_screen(&pty, "Deleted session #", 5).await?;
    wait_screen_clear(&pty, &["begun long ago"], 5).await?;

    pty.write(ESC)?;
    wait_screen(&pty, "begun yesterday", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "answer to begun yesterday", 10).await?;

    pty.write_str("/resume\r")?;
    wait_screen(&pty, "main · open", 10).await?;
    pty.write_str("yesterday")?;
    wait_screen(&pty, "Ctrl+D delete", 5).await?;
    pty.write(CTRL_D)?;
    wait_screen(&pty, "Delete session begun yesterday?", 5).await?;
    pty.write_str("y")?;
    wait_screen(&pty, "Deleted session #", 5).await?;
    wait_screen_clear(&pty, &["begun yesterday"], 5).await?;

    pty.write(ESC)?;
    wait_screen(&pty, "other folder", 5).await?;
    pty.write(ESC)?;
    wait_screen(&pty, "Type a message", 5).await?;
    assert_screen_absent(&pty, "answer to begun yesterday");
    let remaining = acpc_e2e::db_fixtures::open_store(&world.data_dir)
        .await?
        .recent_sessions()
        .await?;
    assert!(
        remaining
            .iter()
            .all(|item| item.title.as_deref() != Some("begun long ago")
                && item.title.as_deref() != Some("begun yesterday")),
        "{remaining:?}"
    );
    exit_tui(&pty).await?;
    assert!(pty.wait_exit(10).await?.status.success());
    Ok(())
}
