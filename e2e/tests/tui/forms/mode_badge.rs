use super::approval_modes::{
    MANUAL, bottom_row, connect_with_message, mode_records, mode_scenario, step_to_mode,
    step_to_planned_mode, wait_for_mode,
};
use super::support::*;
use acpc_e2e::tui_support::{END, HOME, assert_screen};

const DEVIN_MODES: [(&str, &str); 5] = [
    ("accept-edits", "Code"),
    ("smart", "Smart"),
    ("ask", "Ask"),
    ("plan", "Plan"),
    ("bypass", "Bypass Permissions"),
];
const NO_STRICT_MODE: &str = "no mode as strict as Manual";

async fn close(pty: PtySessionHandle, world: &AcpcWorld) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "mode TUI exited with {:?}",
        outcome.status
    );
    world.assert_clean_fixture();
    Ok(())
}

#[tokio::test]
async fn a_harness_that_cannot_ask_before_edits_says_so_once_and_keeps_working()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(&world, &DEVIN_MODES, "ask");
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    connect_with_message(&pty).await?;
    wait_for_mode(&pty, "Code").await?;
    let screen = pty.screen_text();
    assert_eq!(
        screen.matches(NO_STRICT_MODE).count(),
        1,
        "the missing mode should be named once:\n{screen}"
    );
    for badge in ["Smart", "Bypass Permissions", "Ask", "Plan", "Code"] {
        step_to_mode(&pty, badge).await?;
    }
    close(pty, &world).await?;
    assert_eq!(
        mode_records(&world),
        [
            "accept-edits",
            "smart",
            "bypass",
            "ask",
            "plan",
            "accept-edits"
        ]
    );
    Ok(())
}

#[tokio::test]
async fn the_mode_is_chosen_from_a_list_that_a_command_opens() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = mode_scenario(&world, &DEVIN_MODES, "ask");
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    connect_with_message(&pty).await?;
    wait_for_mode(&pty, "Code").await?;
    pty.write_str("/mode\r")?;
    acpc_e2e::tui_support::focus_row_down(&pty, "Plan", DEVIN_MODES.len()).await?;
    pty.write(ENTER)?;
    wait_for_mode(&pty, "Plan").await?;
    pty.write_str("/mode\r")?;
    for row in ["▸ ● Plan", "    Code", "    Bypass Permissions"] {
        wait_screen(&pty, row, 5).await?;
    }
    close(pty, &world).await?;
    assert_eq!(mode_records(&world), ["accept-edits", "plan"]);
    Ok(())
}

#[tokio::test]
async fn a_narrow_mode_list_shows_what_the_selected_mode_does() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = mode_scenario(&world, &DEVIN_MODES, "ask");
    for mode in &mut scenario.controls.modes {
        mode.description = Some(format!(
            "{} reads and searches at once, and never leaves out the last word",
            mode.name
        ));
    }
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_sized_tui(&world, &[], 60, 20)?;
    connect_with_message(&pty).await?;
    pty.write_str("/mode\r")?;
    for (key, name) in [(HOME, "Code"), (END, "Plan")] {
        pty.write(key)?;
        let description = format!("{name} reads and searches");
        let screen = wait_until_screen(&pty, "the whole description", |screen| {
            screen.contains(&description) && screen.contains("the last word")
        })
        .await?;
        assert_eq!(
            screen.matches("the last word").count(),
            1,
            "another mode is described too:\n{screen}"
        );
        assert_screen(&pty, "Esc");
    }
    close_overlay_with_esc(&pty, "the last word").await?;
    close(pty, &world).await
}

#[tokio::test]
async fn a_mode_picked_during_a_turn_is_shown_as_the_next_one() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = mode_scenario(&world, &[MANUAL, ("plan", "Plan")], "manual");
    let finish_file = world.path("finish-turn");
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("still thinking"),
            Step::WaitFile {
                path: finish_file.display().to_string(),
                timeout_ms: Some(20_000),
            },
            finish(),
        ],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("begin\r")?;
    wait_screen(&pty, "still thinking", 10).await?;
    step_to_mode(&pty, "Allow Edits").await?;
    step_to_mode(&pty, "Bypass / Yolo").await?;
    press_and_wait_for_text(&pty, SHIFT_TAB, "Bypass / Yolo → Plan").await?;
    assert_eq!(mode_records(&world), Vec::<String>::new());
    std::fs::write(&finish_file, "")?;
    wait_for_mode(&pty, "Plan").await?;
    close(pty, &world).await?;
    assert_eq!(mode_records(&world), ["plan"]);
    Ok(())
}

#[tokio::test]
async fn the_screen_answers_while_the_harness_changes_its_mode() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = mode_scenario(&world, &DEVIN_MODES, "accept-edits");
    let release = world.path("answer-mode-changes");
    scenario.controls.mode_change_waits_for = Some(release.display().to_string());
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_tui(&world, &[], ROWS)?;
    connect_with_message(&pty).await?;
    wait_for_mode(&pty, "Code").await?;
    step_to_planned_mode(&pty, "Smart").await?;
    step_to_planned_mode(&pty, "Bypass Permissions").await?;
    let screen = type_into_composer(&pty, "typed meanwhile").await?;
    let bottom = bottom_row(&screen);
    assert!(
        bottom.contains("Code →") && bottom.contains("Bypass Permissions"),
        "{screen}"
    );
    assert_eq!(mode_records(&world), Vec::<String>::new());
    pty.write(ENTER)?;
    wait_screen(&pty, "queued", 5).await?;
    std::fs::write(&release, "")?;
    wait_screen(&pty, "echo(model-alpha): typed meanwhile", 10).await?;
    wait_for_mode(&pty, "Bypass Permissions").await?;
    close(pty, &world).await?;
    assert_eq!(mode_records(&world), ["smart", "bypass"]);
    Ok(())
}

#[tokio::test]
async fn a_long_mode_name_leaves_room_for_the_queue_and_the_working_time() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let long_mode = "Plan with a very long name that fills the whole bottom bar";
    let mut scenario = mode_scenario(&world, &[("plan", long_mode)], "plan");
    let finish_file = world.path("finish-turn");
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            text("still thinking"),
            Step::WaitFile {
                path: finish_file.display().to_string(),
                timeout_ms: Some(20_000),
            },
            finish(),
        ],
    }];
    world.seed_fake_harness("main", &scenario);
    let pty = spawn_sized_tui(&world, &[], 60, 20)?;
    wait_screen(&pty, "Type a message", 10).await?;
    pty.write_str("begin\r")?;
    wait_screen(&pty, "still thinking", 10).await?;
    pty.write_str("/deep-research which parser is fastest\r")?;
    wait_until_screen(&pty, "the queue, the mode and the working time", |screen| {
        let bottom = bottom_row(screen);
        ["1 queued", "working", "Plan with a very long"]
            .iter()
            .all(|part| bottom.contains(part))
    })
    .await?;
    std::fs::write(&finish_file, "")?;
    close(pty, &world).await
}
