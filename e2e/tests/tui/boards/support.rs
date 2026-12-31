pub use acpc_e2e::acpc_world::AcpcWorld;
pub use acpc_e2e::fake_acp_spec::{
    AttachScript, CostSpec, FakeVersion, PromptScript, Scenario, Step, finish, text,
};
pub use acpc_e2e::orchestration_support::research::{call, script, wait_file};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, role_paths,
};
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, RIGHT, UP, assert_screen, assert_screen_absent, click_text, exit_tui, settle,
    wait_screen, wait_screen_clear,
};
pub use serde_json::{Value, json};

pub const READY: &str = "Type a message";
pub const WORKERS_LIST: &[u8] = b"\x1bw";
pub const WITH_WORKERS: [&str; 3] = ["--worker", "worker", "--allow-automated-workers"];

pub fn post(text: &str, to: &[&str]) -> Step {
    let arguments = if to.is_empty() {
        json!({"text": text})
    } else {
        json!({"text": text, "to": to})
    };
    call("post", arguments, "posted")
}

fn reopenable(mut scenario: Scenario) -> Scenario {
    scenario.capabilities.load = true;
    scenario.attach = Some(AttachScript {
        steps: vec![finish()],
        ..AttachScript::default()
    });
    scenario
}

pub fn seed_swarm(world: &AcpcWorld, workers: Vec<(&str, Vec<Step>)>) {
    let tasks: Vec<_> = workers
        .iter()
        .map(|(name, _)| json!({"label": name, "task": format!("{name} task")}))
        .collect();
    let (mut lead, _, _) =
        orchestration_capability_scenario(world, "lead", FakeVersion::V2, true, true, false);
    lead.prompts = vec![
        script(vec![
            call("delegate", json!({ "tasks": tasks }), "delegated"),
            text("The workers are on it."),
            finish(),
        ]),
        script(vec![text("All done."), finish()]),
    ];
    lead.repeat_last_prompt = true;
    let (mut worker, _, _) =
        orchestration_capability_scenario(world, "worker", FakeVersion::V1, true, true, false);
    worker.prompts = vec![script(vec![text("no script"), finish()])];
    worker.prompts_by_task = workers
        .into_iter()
        .map(|(name, steps)| (format!("{name} task"), vec![script(steps)]))
        .collect();
    world.seed_fake_harness_as("lead", &reopenable(lead), true);
    world.seed_fake_harness_as("worker", &reopenable(worker), false);
}

pub async fn open_tui(
    world: &AcpcWorld,
    (columns, rows): (u16, u16),
    extra: &[&str],
) -> anyhow::Result<PtySessionHandle> {
    let data_dir = world.data_dir.display().to_string();
    let args: Vec<String> = ["--data-dir", &data_dir, "--harness", "lead"]
        .iter()
        .chain(extra)
        .map(|arg| (*arg).to_owned())
        .collect();
    let program = acpc_e2e::resolve_acpc_bin();
    let pty = PtySession::spawn_sized(
        program.to_str().expect("UTF-8 binary"),
        &args,
        &[],
        &world.workspace,
        columns,
        rows,
    )?;
    wait_screen(&pty, READY, 10).await?;
    Ok(pty)
}

pub async fn send(pty: &PtySessionHandle, line: &str) -> anyhow::Result<()> {
    pty.write_str(line)?;
    settle(150).await;
    pty.write(ENTER)
}

pub async fn open_first_board(pty: &PtySessionHandle) -> anyhow::Result<()> {
    pty.write(WORKERS_LIST)?;
    wait_screen(pty, "Enter details", 10).await?;
    pty.write(ENTER)?;
    wait_screen(pty, "acpc › Swarm", 10).await
}

pub fn signal(world: &AcpcWorld, name: &str) -> anyhow::Result<()> {
    Ok(std::fs::write(world.path(name), "")?)
}

pub async fn close(world: &AcpcWorld, pty: PtySessionHandle) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let ended = pty.wait_exit(10).await?;
    assert!(ended.status.success(), "it ended with {:?}", ended.status);
    assert_logs_clean(&["lead", "worker"].map(|role| role_paths(world, role).0));
    Ok(())
}
