use super::*;
use acpc_e2e::host_client::launch_host;
use acpc_e2e::sqlite::{OutsideAccess, OutsideReader};

#[tokio::test]
async fn another_program_reads_the_log_of_a_running_host() -> anyhow::Result<()> {
    let world = world_with_harnesses();
    let (host, client, _) = launch_host(&world, true).await?;
    let running = "SELECT COUNT(*) FROM program_runs WHERE ended_at_ms IS NULL";
    let errors = "SELECT SUM(times) FROM errors WHERE event = 'unexpected_exit'";
    for (access, seen) in OutsideAccess::ALL.into_iter().zip(1..) {
        fail_in_host(&client).await?;
        wait_for_exits(&world, seen).await?;
        let reader = OutsideReader::open(&database(&world), access)?;
        assert_eq!(reader.number(errors)?, seen, "{access:?}");
        assert_eq!(reader.number(running)?, 1, "{access:?}");
        reader.check_integrity()?;
        reader.close()?;
    }
    let reading = OutsideReader::open(&database(&world), OutsideAccess::ReadOnly)?;
    reading.start_reading()?;
    fail_in_host(&client).await?;
    wait_for_exits(&world, 3).await?;
    reading.close()?;
    let ended = host.wait_exit(15).await?;
    assert!(ended.success(), "{}", ended.stderr);
    let reader = OutsideReader::open(&database(&world), OutsideAccess::ReadOnly)?;
    assert_eq!(reader.number(running)?, 0);
    reader.check_integrity()?;
    reader.close()
}
