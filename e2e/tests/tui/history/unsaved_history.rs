use acpc_e2e::fake_acp_spec::PermissionStep;
use acpc_e2e::interactive::wait_for_file;

use super::support::*;

const NOT_SAVED: &str = "Cannot save the conversation: database or disk is full";

fn held_until(world: &AcpcWorld, name: &str) -> Step {
    Step::WaitFile {
        path: world.path(name).display().to_string(),
        timeout_ms: Some(30_000),
    }
}

fn reached(world: &AcpcWorld, name: &str) -> Step {
    Step::WriteFile {
        path: world.path(name).display().to_string(),
        content: name.into(),
    }
}

#[tokio::test]
async fn a_full_disk_is_named_and_nothing_is_lost() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = echo_scenario(&world);
    scenario.prompt_at_most_once = false;
    scenario.prompts.insert(
        0,
        PromptScript {
            expect_text: Some("start".into()),
            ack: None,
            steps: vec![
                reached(&world, "started"),
                held_until(&world, "disk-is-full"),
                text("written while the disk was full"),
                Step::Permission(PermissionStep {
                    id: "held-request".into(),
                    title: "Held request".into(),
                    ..PermissionStep::default()
                }),
                reached(&world, "answered"),
                finish(),
            ],
        },
    );
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[])?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("start\r")?;
    wait_for_file(&world.path("started"), 10).await?;
    let connection = acpc_e2e::db_fixtures::connect(&world.data_dir).await?;
    connection
        .execute(
            "CREATE TRIGGER disk_is_full BEFORE INSERT ON session_events \
             BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END",
            (),
        )
        .await?;
    std::fs::write(world.path("disk-is-full"), "")?;
    wait_screen(&pty, NOT_SAVED, 10).await?;
    pty.write_str("one more thing\r")?;
    wait_screen(&pty, "▸ one more thing", 10).await?;
    pty.write(ESC)?;
    wait_for_file(&world.path("answered"), 10).await?;
    connection.execute("DROP TRIGGER disk_is_full", ()).await?;
    wait_screen(&pty, "written while the disk was full", 10).await?;
    wait_screen_clear(&pty, &[NOT_SAVED, "working", "cancelling"], 10).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "› one more thing", 10).await?;
    exit_tui(&pty).await
}
