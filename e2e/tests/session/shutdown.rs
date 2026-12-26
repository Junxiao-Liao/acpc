use acpc_e2e::acpc_world::{AcpcWorld, standard_scenario};
use acpc_e2e::fake_acp_spec::{
    FakeVersion, PermissionStep, PromptScript, SaveOnStop, Step, finish, text,
};
use acpc_e2e::process_control::process_alive;
#[cfg(unix)]
use acpc_e2e::{
    acpc_world::harness_is_closed,
    process::{CliSession, wait_for_path},
    process_control::{Signal, send_signal},
    pty::PtySession,
    resolve_acpc_bin,
    tui_support::{settle, wait_screen},
};

async fn harness_state_after_quit(save_ms: u64, needs_termination_signal: bool) -> Option<String> {
    let world = AcpcWorld::new();
    let saved = world.path("harness-state.txt");
    let mut scenario = standard_scenario(&world, FakeVersion::V2);
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![text("answer"), finish()],
    }];
    scenario.save_on_stop = Some(SaveOnStop {
        file: saved.display().to_string(),
        save_ms,
        needs_termination_signal,
    });
    world.seed_fake_harness("saving", &scenario);
    let started = std::time::Instant::now();
    let completed = world.prompt("saving", "hello").await;
    assert!(completed.success(), "{completed:?}");
    assert!(
        started.elapsed().as_secs() < 10,
        "stopping the harness took {:?}",
        started.elapsed()
    );
    let pid = std::fs::read_to_string(&world.pid_file)
        .expect("fake harness pid file")
        .trim()
        .parse::<u32>()
        .expect("fake harness pid");
    assert!(!process_alive(pid), "the harness survived acpc");
    std::fs::read_to_string(saved).ok()
}

#[tokio::test]
async fn harness_can_save_its_state_after_its_input_closes() {
    assert_eq!(
        harness_state_after_quit(200, false).await.as_deref(),
        Some("saved")
    );
}

#[cfg(unix)]
#[tokio::test]
async fn harness_that_ignores_closed_input_is_asked_to_terminate_first() {
    assert_eq!(
        harness_state_after_quit(200, true).await.as_deref(),
        Some("saved")
    );
}

#[tokio::test]
async fn harness_that_never_stops_is_killed_after_the_grace_period() {
    assert_eq!(harness_state_after_quit(60_000, false).await, None);
}

#[tokio::test]
async fn a_crash_loses_no_text_that_was_already_written() {
    let world = AcpcWorld::new();
    let mut scenario = standard_scenario(&world, FakeVersion::V1);
    let pieces: Vec<String> = (0..180).map(|index| format!("[part {index}]")).collect();
    scenario.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: vec![
            Step::Permission(PermissionStep {
                id: "unanswered".into(),
                title: "Run fixture command".into(),
                command: Some("echo fixture".into()),
                no_wait: true,
                ..PermissionStep::default()
            }),
            Step::Chunks {
                pieces: pieces.clone(),
                message_id: None,
            },
            Step::Exit { code: 7 },
        ],
    }];
    world.seed_fake_harness("crashing", &scenario);
    let completed = world
        .prompt_extra("crashing", "hello", &["--dangerously-allow-all"])
        .await;
    assert!(!completed.success(), "{completed:?}");
    assert_eq!(completed.stdout, pieces.concat());
    assert!(
        completed.stderr.contains("exited with code 7"),
        "{}",
        completed.stderr
    );
}

#[cfg(unix)]
fn world_with_a_harness_that_never_answers() -> anyhow::Result<AcpcWorld> {
    let world = AcpcWorld::new();
    let script = format!("echo $$ > '{}'; exec sleep 600", world.pid_file.display());
    let arguments = ["-c".to_owned(), script];
    let shell = std::path::Path::new("sh");
    acpc_e2e::seed_harness(&world.data_dir, "silent", shell, &arguments, &[], true)?;
    Ok(world)
}

#[cfg(unix)]
async fn assert_harness_ends(world: &AcpcWorld) {
    for _ in 0..60 {
        if harness_is_closed(&world.pid_file) {
            return;
        }
        settle(75).await;
    }
    panic!("the harness outlived acpc");
}

#[cfg(unix)]
#[tokio::test]
async fn a_harness_that_never_answers_ends_with_a_terminal_that_closes() -> anyhow::Result<()> {
    for signal in [Signal::Hangup, Signal::Term] {
        let world = world_with_a_harness_that_never_answers()?;
        let arguments = [
            "--cwd".to_owned(),
            world.workspace.display().to_string(),
            "--data-dir".to_owned(),
            world.data_dir.display().to_string(),
        ];
        let program = resolve_acpc_bin();
        let pty = PtySession::spawn(
            &program.display().to_string(),
            &arguments,
            &[],
            &world.workspace,
        )?;
        wait_screen(&pty, "Type a message", 10).await?;
        pty.write_str("hello\r")?;
        wait_for_path(&world.pid_file, 10).await?;
        assert!(pty.pid().is_some_and(|pid| send_signal(pid, signal)));
        assert_harness_ends(&world).await;
        pty.wait_exit(8).await?;
    }
    Ok(())
}

#[cfg(unix)]
#[tokio::test]
async fn a_harness_that_never_answers_ends_with_a_run_that_is_stopped() -> anyhow::Result<()> {
    let world = world_with_a_harness_that_never_answers()?;
    let mut command = world.command();
    command
        .args(["--prompt", "hello", "--cwd"])
        .arg(&world.workspace);
    let mut run = CliSession::spawn_command(command)?;
    run.close_stdin();
    wait_for_path(&world.pid_file, 10).await?;
    assert!(send_signal(run.pid(), Signal::Term));
    let ended = run.wait_exit(8).await?;
    assert!(!ended.success());
    assert_harness_ends(&world).await;
    Ok(())
}
