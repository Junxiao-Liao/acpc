use super::slash_command_aliases::{clear_composer, type_text};
use super::support::*;
use acpc_e2e::tui_support::mouse_click;

const ALPHA: &str = "core/src/alpha_story.rs";
const RANK_ALPHA: &str = "core/src/alpha_rank.rs";
const TARGET_ALPHA: &str = "target/generated/alpha_target.rs";
const IGNORED_ALPHA: &str = "ignored/alpha_ignored.rs";
const LONG_PATH: &str = "deeply/nested/directories/for/file/completion/with/a/very/descriptive/long_file_name_target.rs";

fn create_workspace_file(world: &AcpcWorld, relative: &str) {
    let path = world.workspace.join(relative);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("completion parent");
    }
    std::fs::write(path, "completion fixture\n").expect("completion file");
}

fn seed_completion_workspace(world: &AcpcWorld) {
    for relative in [ALPHA, RANK_ALPHA, TARGET_ALPHA, IGNORED_ALPHA, LONG_PATH] {
        create_workspace_file(world, relative);
    }
    std::fs::write(world.workspace.join(".gitignore"), "ignored/\n").expect("gitignore");
}

#[tokio::test]
async fn every_match_can_be_reached_with_the_arrow_keys() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    for number in 10..40 {
        create_workspace_file(&world, &format!("part-{number}/mod.rs"));
    }
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    type_text(&pty, "@mod").await?;
    wait_screen(&pty, "part-10/mod.rs", 8).await?;
    assert_screen_absent(&pty, "part-18/mod.rs");
    for _ in 0..29 {
        pty.write(DOWN)?;
    }
    wait_screen(&pty, "▸ part-39/mod.rs", 5).await?;
    pty.write(ENTER)?;
    wait_screen(&pty, "@part-39/mod.rs", 5).await?;
    exit_success(pty, "file completion TUI").await?;
    Ok(())
}

#[tokio::test]
async fn a_path_is_repeated_in_full_only_when_its_row_shortens_it() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    create_workspace_file(&world, LONG_PATH);
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    for (columns, rows_with_the_whole_path) in [(120, 1), (60, 0)] {
        let pty = spawn_sized_tui(&world, columns, 30)?;
        wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
        type_text(&pty, "@long_file").await?;
        wait_screen(&pty, "long_file_name_target.rs", 8).await?;
        let screen = pty.screen_text();
        assert_eq!(
            screen.matches(LONG_PATH).count(),
            rows_with_the_whole_path,
            "{screen}"
        );
        assert_eq!(
            screen.matches("deeply/nested/directories/").count(),
            1,
            "{screen}"
        );
        exit_success(pty, "file completion TUI").await?;
    }
    Ok(())
}

#[tokio::test]
async fn a_folder_that_cannot_be_read_is_named() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_python_trio(&world, &generic_echo_scenario(&world))?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    std::fs::remove_dir_all(&world.workspace)?;
    type_text(&pty, "@mod").await?;
    wait_screen(&pty, "The files of this folder could not be read", 5).await?;
    exit_success(pty, "file completion TUI").await?;
    Ok(())
}

fn line_position(screen: &str, needle: &str) -> Option<usize> {
    screen.lines().position(|line| line.contains(needle))
}

#[tokio::test]
async fn at_completion_fuzzy_accept_low_priority_and_cancellable() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    seed_completion_workspace(&world);
    #[cfg(unix)]
    {
        let outside = world.path("outside_secret.rs");
        std::fs::write(&outside, "outside\n")?;
        std::os::unix::fs::symlink(&outside, world.workspace.join("linked_secret.rs"))?;
    }
    let scenario = generic_echo_scenario(&world);
    seed_python_trio(&world, &scenario)?;
    let pty = spawn_tui(&world)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;

    type_text(&pty, "@cst").await?;
    wait_screen(&pty, ALPHA, 8).await?;
    wait_screen(&pty, "↑↓ move · Tab/Enter insert · Esc close", 5).await?;
    pty.write(ENTER)?;
    settle(200).await;
    pty.write_str("please")?;
    pty.write(ENTER)?;
    wait_screen(
        &pty,
        "echo(model-alpha): @core/src/alpha_story.rs please",
        8,
    )
    .await?;

    type_text(&pty, "@alpha").await?;
    wait_screen(&pty, TARGET_ALPHA, 8).await?;
    wait_screen(&pty, IGNORED_ALPHA, 5).await?;
    let screen = pty.screen_text();
    let normal = line_position(&screen, RANK_ALPHA).expect("normal alpha row");
    let target = line_position(&screen, TARGET_ALPHA).expect("target alpha row");
    let ignored = line_position(&screen, IGNORED_ALPHA).expect("ignored alpha row");
    assert!(
        normal < target && normal < ignored,
        "low-priority completion rows outranked the normal match:\n{screen}"
    );
    let line_index = screen
        .lines()
        .position(|line| line.contains(TARGET_ALPHA))
        .expect("target row index");
    let line = screen.lines().nth(line_index).unwrap_or_default();
    let byte_column = line.find(TARGET_ALPHA).expect("target column");
    let column = line[..byte_column].chars().count() as u16 + 1;
    pty.write(&mouse_click(column, line_index as u16 + 1))?;
    settle(250).await;
    pty.write_str("mouse")?;
    pty.write(ENTER)?;
    wait_screen(
        &pty,
        "echo(model-alpha): @target/generated/alpha_target.rs mouse",
        8,
    )
    .await?;

    type_text(&pty, "@core/src/").await?;
    wait_screen(&pty, ALPHA, 6).await?;
    clear_composer(&pty, 10).await?;
    settle(250).await;

    type_text(&pty, "@long_file").await?;
    wait_screen(&pty, LONG_PATH, 8).await?;
    let screen = pty.screen_text();
    let row = screen
        .lines()
        .find(|line| line.contains(LONG_PATH))
        .unwrap_or_default();
    assert!(
        !row.contains('…'),
        "long completion path is clipped without a full-path detail path:\n{screen}"
    );
    pty.write(ESC)?;
    settle(350).await;
    assert!(
        !pty.screen_text().contains(LONG_PATH),
        "file completion popup did not close on Esc:\n{}",
        pty.screen_text()
    );
    assert_screen(&pty, "@long_file");
    clear_composer(&pty, 10).await?;
    settle(250).await;

    #[cfg(unix)]
    {
        type_text(&pty, "@secret").await?;
        settle(700).await;
        let screen = pty.screen_text();
        assert!(
            !screen.contains("outside_secret.rs") && !screen.contains("linked_secret.rs"),
            "completion escaped the workspace through a symlink:\n{screen}"
        );
        clear_composer(&pty, 7).await?;
        settle(200).await;
    }

    exit_success(pty, "file completion TUI").await?;
    world.assert_clean_fixture();
    Ok(())
}
