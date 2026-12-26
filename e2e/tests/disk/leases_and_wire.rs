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

fn seed_wire_files(world: &AcpcWorld, count: usize, bytes: u64) -> anyhow::Result<()> {
    for index in 0..count {
        seed_wire_file(world, &format!("acp-wire-seeded-{index:02}.jsonl"), bytes)?;
    }
    Ok(())
}

fn was_seeded(path: &Path) -> bool {
    path.display().to_string().contains("acp-wire-seeded-")
}

#[tokio::test]
async fn many_small_wire_traces_are_kept() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    world.seed_fake_harness("wire-count", &simple_scenario("wire count"));
    seed_wire_files(&world, 20, 1024)?;
    run_traced_prompt(&world, "wire-count", "wire count").await?;
    assert_eq!(wire_files(&world)?.len(), 21);
    assert_new_wire_frames(&world)?;
    Ok(())
}

#[tokio::test]
async fn the_oldest_wire_traces_make_room_for_a_new_one() -> anyhow::Result<()> {
    const PART_BYTES: u64 = 32 * 1024 * 1024;
    let world = AcpcWorld::new();
    world.seed_fake_harness("wire-bytes", &simple_scenario("wire bytes"));
    seed_wire_files(&world, 18, PART_BYTES)?;
    run_traced_prompt(&world, "wire-bytes", "wire byte cap").await?;
    let files = wire_files(&world)?;
    let total = wire_total_bytes(&files)?;
    assert!(
        total <= 16 * PART_BYTES,
        "wire traces exceeded total byte cap: {total} bytes across {files:?}"
    );
    let mut kept: Vec<_> = files
        .iter()
        .filter(|path| was_seeded(path))
        .filter_map(|path| {
            path.file_stem()?
                .to_str()?
                .rsplit('-')
                .next()?
                .parse::<u32>()
                .ok()
        })
        .collect();
    kept.sort_unstable();
    assert_eq!(kept, (3..18).collect::<Vec<_>>());
    Ok(())
}

#[tokio::test]
async fn a_long_wire_trace_continues_in_a_second_file() -> anyhow::Result<()> {
    let world = AcpcWorld::new();
    let mut scenario = simple_scenario("the end of a long session");
    let large = Step::LargeUpdate { megabytes: 20 };
    scenario.prompts[0]
        .steps
        .splice(0..0, [large.clone(), large]);
    world.seed_fake_harness("wire-long", &scenario);
    run_traced_prompt(&world, "wire-long", "wire parts").await?;
    let mut files = wire_files(&world)?;
    files.sort_by_key(|path| path.display().to_string().len());
    assert_eq!(files.len(), 2, "{files:?}");
    assert!(std::fs::read_to_string(&files[0])?.contains("session/prompt"));
    let second = std::fs::read_to_string(&files[1])?;
    assert!(second.contains("the end of a long session"));
    assert!(second.contains("end_turn"));
    Ok(())
}
