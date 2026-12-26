use acpc_e2e::acpc_world::AcpcWorld;
use acpc_e2e::fake_acp_spec::{FakeVersion, PermissionStep, PromptScript, Step, finish, text};
use acpc_e2e::orchestration_support::{
    assert_logs_clean, orchestration_capability_scenario, orchestration_scenario,
};

const APPROVED: [&str; 8] = [
    "acpc-worker delegate --task 'read the parser'",
    "acpc-worker delegate 'read the parser' --label parser",
    "acpc-worker delegate --task 'read the parser' --timeout-secs 300",
    "acpc-worker delegate --resume-handle abc",
    "acpc-worker delegate --resume-handle abc --task 'go on' --timeout-secs 60 --native-resume",
    "acpc-worker delegate --stdin --label parser",
    "acpc-worker resolve-review ticket --stdin",
    "acpc-worker cancel abc",
];

const APPROVED_IN_A_POSIX_SHELL: &str =
    "acpc-worker delegate --task 'it'\\''s issue #12:\n read a; b & c'";

const ASKED: [&str; 9] = [
    "acpc-worker delegate",
    "acpc-worker delegate --task 'read the parser' && make deploy",
    "acpc-worker delegate --task 'read the parser' --exec make",
    "acpc-worker delegate --tasks-json '[]' --label parser",
    "acpc-worker delegate --stdin --timeout-secs 60",
    "acpc-worker cancel abc def",
    "acpc-worker deploy",
    "acpc-worker delegate look # '\nmake deploy # '",
    "acpc-worker delegate 'look\\'' ; make deploy #'",
];

fn permission(index: usize, command: &str, approved: bool) -> Step {
    Step::Permission(PermissionStep {
        id: format!("command-{index}"),
        title: format!("Run command {index}"),
        command: Some(command.into()),
        expect_outcome: Some("selected".into()),
        expect_option_id: Some(if approved { "once" } else { "deny" }.into()),
        ..PermissionStep::default()
    })
}

#[tokio::test]
async fn only_well_formed_worker_commands_run_without_asking() {
    let world = AcpcWorld::new();
    let (mut lead, lead_log, _) =
        orchestration_capability_scenario(&world, "lead", FakeVersion::V1, true, false, false);
    lead.expect_delegation_env = None;
    let approved = APPROVED.iter().map(|command| (*command, true));
    let asked = ASKED.iter().map(|command| (*command, false));
    lead.prompts = vec![PromptScript {
        expect_text: None,
        ack: None,
        steps: approved
            .chain(asked)
            .chain([(APPROVED_IN_A_POSIX_SHELL, cfg!(unix))])
            .enumerate()
            .map(|(index, (command, approved))| permission(index, command, approved))
            .chain([text("checked"), finish()])
            .collect(),
    }];
    let (worker, _, _) = orchestration_scenario(&world, "worker", FakeVersion::V1, false);
    world.seed_fake_harness_as("lead", &lead, true);
    world.seed_fake_harness_as("worker", &worker, false);
    let completed = world
        .prompt_extra(
            "lead",
            "check the commands",
            &["--worker", "worker", "--allow-automated-workers"],
        )
        .await;
    assert!(completed.success(), "{}", completed.stderr);
    assert_eq!(completed.stdout, "checked");
    assert_logs_clean(&[lead_log]);
}
