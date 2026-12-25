use acpc_e2e::db_fixtures::open_store;

use super::support::*;

const REMEMBERED_PROMPTS: usize = 200;

#[tokio::test]
async fn up_recalls_the_last_two_hundred_prompts() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let scenario = pty_mock_scenario(&world.fixture_log);
    seed_python_trio(&world, &scenario).await?;
    let workspace = std::fs::canonicalize(&world.workspace)?
        .to_string_lossy()
        .into_owned();
    let store = open_store(&world.data_dir).await?;
    for number in 1..=REMEMBERED_PROMPTS {
        store
            .append_prompt_history(&workspace, &format!("old prompt {number:03}"))
            .await?;
    }
    drop(store);

    let pty = spawn_tui(&world, ROWS)?;
    wait_screen(&pty, COMPOSER_OFFLINE, 10).await?;
    pty.write(UP)?;
    wait_screen(&pty, "old prompt 200", 5).await?;
    for _ in 1..REMEMBERED_PROMPTS {
        pty.write(UP)?;
        settle(10).await;
    }
    wait_screen(&pty, "old prompt 001", 10).await?;
    exit_success(pty, "prompt history TUI").await?;
    Ok(())
}
