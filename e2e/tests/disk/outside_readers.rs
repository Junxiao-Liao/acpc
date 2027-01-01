use super::lost_wal::AnsweringApp;
use super::support::*;
use acpc_e2e::sqlite::{OutsideAccess, OutsideReader};

const SESSIONS: &str = "SELECT COUNT(*) FROM sessions";
const FIRST_HALF: &str = "SELECT COUNT(*) FROM session_events WHERE payload LIKE '%first half%'";

async fn wait_until_the_first_half_is_stored(running: &AnsweringApp) -> anyhow::Result<()> {
    for _ in 0..200 {
        if db::scalar_count(&running.world.data_dir, FIRST_HALF).await? > 0 {
            return Ok(());
        }
        sleep(Duration::from_millis(50)).await;
    }
    anyhow::bail!("the first half was not stored in 10 s")
}

async fn read_while_acpc_answers(access: OutsideAccess) -> anyhow::Result<()> {
    let running = AnsweringApp::start().await?;
    let database = running.world.data_dir.join("acpc.db");
    wait_until_the_first_half_is_stored(&running).await?;
    for _ in 0..5 {
        let reader = OutsideReader::open(&database, access)?;
        assert_eq!(reader.number(SESSIONS)?, 1, "{access:?}");
        assert_eq!(reader.number(FIRST_HALF)?, 1, "{access:?}");
        reader.check_integrity()?;
        reader.close()?;
    }
    let started = running.world.run(&["harness", "list"], 30).await;
    assert!(started.success(), "{access:?}: {}", started.stderr);
    let world = running.finish().await?;

    let reader = OutsideReader::open(&database, access)?;
    reader.check_integrity()?;
    reader.close()?;
    let next = world.prompt("running", "hello again").await;
    assert!(next.success(), "{access:?}: {next:?}");
    let reader = OutsideReader::open(&database, access)?;
    assert_eq!(reader.number(SESSIONS)?, 2, "{access:?}");
    reader.check_integrity()?;
    reader.close()
}

#[tokio::test]
async fn another_program_reads_the_history_of_a_running_acpc() -> anyhow::Result<()> {
    read_while_acpc_answers(OutsideAccess::ReadAndWrite).await
}

#[tokio::test]
async fn another_program_reads_the_history_without_the_right_to_write() -> anyhow::Result<()> {
    read_while_acpc_answers(OutsideAccess::ReadOnly).await
}

#[tokio::test]
async fn acpc_saves_while_another_program_keeps_reading() -> anyhow::Result<()> {
    let running = AnsweringApp::start().await?;
    let database = running.world.data_dir.join("acpc.db");
    wait_until_the_first_half_is_stored(&running).await?;
    let readers = OutsideAccess::ALL
        .into_iter()
        .map(|access| {
            let reader = OutsideReader::open(&database, access)?;
            reader.start_reading()?;
            Ok(reader)
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let _world = running.finish().await?;
    for reader in readers {
        assert_eq!(reader.number(FIRST_HALF)?, 1);
        reader.close()?;
    }
    let reader = OutsideReader::open(&database, OutsideAccess::ReadOnly)?;
    reader.check_integrity()?;
    reader.close()
}
