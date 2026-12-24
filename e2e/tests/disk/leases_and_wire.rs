use super::support::*;

fn lease_directory(world: &AcpcWorld) -> PathBuf {
    world.data_dir.join("session-leases")
}

fn lease_entries(world: &AcpcWorld) -> anyhow::Result<Vec<PathBuf>> {
    let directory = lease_directory(world);
    if !directory.exists() {
        return Ok(Vec::new());
    }
    let mut entries = Vec::new();
    for entry in std::fs::read_dir(directory)? {
        entries.push(entry?.path());
    }
    Ok(entries)
}

fn create_lease_file(world: &AcpcWorld, id: Uuid) -> anyhow::Result<std::fs::File> {
    let directory = lease_directory(world);
    std::fs::create_dir_all(&directory)?;
    let mut options = std::fs::OpenOptions::new();
    options.read(true).write(true).create(true).truncate(false);
    acpc_core::db::restrict_file_mode(&mut options);
    Ok(options.open(directory.join(id.to_string()))?)
}

#[tokio::test]
async fn clean_close_unlinks_session_leases_and_startup_sweeps_stale_files() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("lease-clean", &simple_scenario("lease clean"));
    let completed = world.prompt("lease-clean", "lease cleanup").await;
    assert!(completed.success(), "{completed:?}");
    assert!(
        lease_entries(&world)?.is_empty(),
        "clean prompt left session lease files behind: {:?}",
        lease_entries(&world)?
    );

    let stale_id = Uuid::new_v4();
    drop(create_lease_file(&world, stale_id)?);
    let stale_path = lease_directory(&world).join(stale_id.to_string());
    assert!(stale_path.exists());
    let swept = world.run(&["harness", "list"], 15).await;
    assert!(swept.success(), "startup sweep command failed: {swept:?}");
    assert!(
        !stale_path.exists(),
        "startup left stale unlocked lease file {stale_path:?}"
    );
    Ok(())
}

#[tokio::test]
async fn startup_sweep_preserves_locked_leases_but_removes_unlocked_deleted_sessions()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let lease_id = Uuid::new_v4();
    let file = create_lease_file(&world, lease_id)?;
    file.try_lock()
        .expect("fresh lease fixture should lock cleanly");
    let lease_path = lease_directory(&world).join(lease_id.to_string());
    let first = world.run(&["harness", "list"], 15).await;
    assert!(first.success(), "first sweep command failed: {first:?}");
    assert!(
        lease_path.exists(),
        "startup sweep removed an actively locked lease file"
    );
    drop(file);
    let second = world.run(&["harness", "list"], 15).await;
    assert!(second.success(), "second sweep command failed: {second:?}");
    assert!(
        !lease_path.exists(),
        "startup sweep kept an unlocked lease for a deleted session"
    );
    Ok(())
}

fn seed_wire_file(world: &AcpcWorld, name: &str, bytes: u64) -> anyhow::Result<()> {
    let directory = world.data_dir.join("logs");
    std::fs::create_dir_all(&directory)?;
    let file = std::fs::File::create(directory.join(name))?;
    file.set_len(bytes)?;
    Ok(())
}

fn seed_wire_files(world: &AcpcWorld, bytes: u64) -> anyhow::Result<()> {
    for index in 0..8 {
        seed_wire_file(
            world,
            &format!("acp-wire-seeded-{index:02}.jsonl"),
            bytes,
        )?;
    }
    Ok(())
}

#[tokio::test]
async fn wire_trace_count_cap_evicts_oldest_before_creating_a_new_trace() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("wire-count", &simple_scenario("wire count"));
    seed_wire_files(&world, 1024)?;
    run_traced_prompt(&world, "wire-count", "wire count cap").await?;
    let files = wire_files(&world)?;
    assert!(
        files.len() <= 8,
        "wire trace file count exceeded cap: {} files: {files:?}",
        files.len()
    );
    assert_new_wire_frames(&world)?;
    Ok(())
}

#[tokio::test]
async fn wire_trace_total_byte_cap_evicts_seeded_traces_before_creating_a_new_trace()
-> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("wire-bytes", &simple_scenario("wire bytes"));
    seed_wire_files(&world, 8 * 1024 * 1024)?;
    run_traced_prompt(&world, "wire-bytes", "wire byte cap").await?;
    let files = wire_files(&world)?;
    let total = wire_total_bytes(&files)?;
    assert!(
        files.len() <= 8,
        "wire byte test left too many files: {} files: {files:?}",
        files.len()
    );
    assert!(
        total <= 64 * 1024 * 1024,
        "wire traces exceeded total byte cap: {total} bytes across {files:?}"
    );
    assert_new_wire_frames(&world)?;
    Ok(())
}
