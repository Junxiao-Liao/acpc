pub use acpc_e2e::acpc_world::AcpcWorld;
pub use acpc_e2e::fake_acp_spec::{
    AttachScript, ElicitStep, PermissionOptionSpec, PermissionStep, PromptScript, Scenario, Step,
    finish, standard_permission_options, text,
};
pub use acpc_e2e::pty::{PtySession, PtySessionHandle};
pub use acpc_e2e::tui_support::{
    DOWN, ENTER, ESC, RIGHT, assert_screen, assert_screen_absent, exit_tui,
    hold_key_until_seen_repeatedly, settle, wait_screen, wait_screen_clear,
};
pub use serde_json::{Value, json};

pub const NARROW: (u16, u16) = (60, 20);
pub const WIDE: (u16, u16) = (120, 36);
pub const END: &[u8] = b"\x1b[F";
pub const LAST_BUTTON: &str = "Esc Cancel";
const ANSWER_DELAY_MILLIS: u64 = 350;

pub fn permission(id: &str, tool_call: Value, expect_option_id: Option<&str>) -> PermissionStep {
    PermissionStep {
        id: id.into(),
        title: "unused".into(),
        tool_call: Some(tool_call),
        expect_outcome: expect_option_id.map(|_| "selected".into()),
        expect_option_id: expect_option_id.map(ToOwned::to_owned),
        ..PermissionStep::default()
    }
}

pub fn command_call(title: &str, command: &str) -> Value {
    json!({
        "toolCallId": title,
        "kind": "execute",
        "title": title,
        "rawInput": {"command": command},
    })
}

pub fn script(prompt: &str, steps: Vec<Step>) -> PromptScript {
    PromptScript {
        expect_text: Some(prompt.into()),
        ack: None,
        steps,
    }
}

pub fn seed(world: &AcpcWorld, prompts: Vec<PromptScript>) {
    seed_scenario(
        world,
        Scenario {
            prompts,
            ..Scenario::v1()
        },
    );
}

pub fn seed_resumed(world: &AcpcWorld) {
    seed_scenario(
        world,
        Scenario {
            attach: Some(AttachScript {
                steps: vec![
                    Step::State {
                        state: "idle".into(),
                        stop_reason: None,
                    },
                    finish(),
                ],
                ..AttachScript::default()
            }),
            ..Scenario::v2()
        },
    );
}

fn seed_scenario(world: &AcpcWorld, scenario: Scenario) {
    let mut scenario = scenario.named("approver").session("approvals");
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.pid_file = Some(world.pid_file.display().to_string());
    world.seed_fake_harness("main", &scenario);
}

pub fn open(
    world: &AcpcWorld,
    (cols, rows): (u16, u16),
    extra_args: &[&str],
) -> anyhow::Result<PtySessionHandle> {
    let mut args = vec![
        "--cwd".to_owned(),
        world.workspace.display().to_string(),
        "--data-dir".to_owned(),
        world.data_dir.display().to_string(),
    ];
    args.extend(extra_args.iter().map(|arg| (*arg).to_owned()));
    PtySession::spawn_sized(
        acpc_e2e::resolve_acpc_bin().to_str().expect("UTF-8 binary"),
        &args,
        &[],
        &world.workspace,
        cols,
        rows,
    )
}

pub async fn send(pty: &PtySessionHandle, prompt: &str) -> anyhow::Result<()> {
    wait_screen(pty, "Type a message", 10).await?;
    pty.write_str(prompt)?;
    pty.write(ENTER)
}

pub async fn press(pty: &PtySessionHandle, key: &[u8]) -> anyhow::Result<()> {
    settle(ANSWER_DELAY_MILLIS).await;
    pty.write(key)
}

pub async fn close(pty: PtySessionHandle, world: &AcpcWorld) -> anyhow::Result<()> {
    exit_tui(&pty).await?;
    let outcome = pty.wait_exit(10).await?;
    assert!(
        outcome.status.success(),
        "terminal app exited with {:?}",
        outcome.status
    );
    world.assert_clean_fixture();
    Ok(())
}
