use crate::failure_details::{ShownAsyncChild, show};
use crate::waiting::{LOG_WAIT_VARIABLE, LONGER_THAN_THE_LOG_NEEDS, at_least_the_longest_wait};
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::fake_acp_spec::Scenario;

pub const CREDENTIAL_NAME: &str = "ACPC_TEST_CREDENTIAL";
pub const CREDENTIAL_VALUE: &str = "fake-test-credential";

#[derive(Debug)]
pub struct Completed {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Completed {
    pub fn success(&self) -> bool {
        self.code == Some(0)
    }

    pub fn session_id(&self) -> Option<String> {
        crate::session_id_from_stderr(&self.stderr)
    }
}

pub struct AcpcWorld {
    pub root: tempfile::TempDir,
    pub workspace: PathBuf,
    pub data_dir: PathBuf,
    pub fixture_log: PathBuf,
    pub pid_file: PathBuf,
}

impl Default for AcpcWorld {
    fn default() -> Self {
        Self::new()
    }
}

impl AcpcWorld {
    pub fn new() -> Self {
        let root = crate::temporary_folder().expect("tempdir");
        let workspace = root.path().join("workspace");
        std::fs::create_dir_all(&workspace).expect("workspace dir");
        let data_dir = root.path().join("data");
        let fixture_log = root.path().join("fixture.log");
        let pid_file = root.path().join("harness.pid");
        Self {
            root,
            workspace,
            data_dir,
            fixture_log,
            pid_file,
        }
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.root.path().join(name)
    }

    pub fn command(&self) -> tokio::process::Command {
        let mut command = tokio::process::Command::new(crate::resolve_acpc_bin());
        command
            .arg("--data-dir")
            .arg(&self.data_dir)
            .env(LOG_WAIT_VARIABLE, LONGER_THAN_THE_LOG_NEEDS)
            .env_remove(CREDENTIAL_NAME)
            .env_remove("ACPC_BRIDGE_TOKEN")
            .env_remove("ACPC_SUBAGENT_SOCK")
            .env_remove("ACPC_SUBAGENT_TOKEN")
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .kill_on_drop(true);
        command
    }

    pub fn seed_fake_harness(&self, id: &str, scenario: &Scenario) {
        self.seed_fake_harness_as(id, scenario, true);
    }

    pub fn write_harness_scenario(&self, id: &str, scenario: &Scenario) -> PathBuf {
        let scenario_file = self.path(&format!("{id}.scenario.json"));
        std::fs::write(&scenario_file, scenario.to_json()).expect("write fake harness scenario");
        scenario_file
    }

    pub fn seed_fake_harness_as(&self, id: &str, scenario: &Scenario, default: bool) {
        let mut env: Vec<(String, String)> = scenario
            .expect_env
            .iter()
            .map(|expectation| (expectation.name.clone(), expectation.value.clone()))
            .collect();
        let scenario_file = self.write_harness_scenario(id, scenario);
        env.push((
            "ACPC_FAKE_SCENARIO_FILE".into(),
            scenario_file.display().to_string(),
        ));
        crate::seed_harness(
            &self.data_dir,
            id,
            &crate::resolve_fake_acp_bin(),
            &[],
            &env,
            default,
        )
        .expect("seed fake harness");
    }

    pub async fn seed_waiting_login(&self, id: &str, scenario: &Scenario) -> WaitingLogin {
        let scenario_file = self.write_harness_scenario(id, scenario);
        let process_id_file = self.path(&format!("{id}.login.pid"));
        let mut command = self.command();
        command
            .args(["harness", "add", id])
            .arg(crate::resolve_fake_acp_bin())
            .arg("--env")
            .arg(format!(
                "ACPC_FAKE_SCENARIO_FILE={}",
                scenario_file.display()
            ))
            .arg("--login-command")
            .arg(crate::target_binary("mock_login"))
            .arg("--login-arg")
            .arg(&process_id_file)
            .arg("--default");
        let added = Box::pin(run_capture(&mut command, 10)).await;
        assert!(added.success(), "add harness {id}: {}", added.stderr);
        WaitingLogin { process_id_file }
    }

    pub async fn run(&self, args: &[&str], timeout_secs: u64) -> Completed {
        let mut command = self.command();
        command.args(args);
        Box::pin(run_capture(&mut command, timeout_secs)).await
    }

    pub async fn run_in(&self, args: &[&str], cwd: &Path, timeout_secs: u64) -> Completed {
        let mut command = self.command();
        command.args(args).current_dir(cwd);
        Box::pin(run_capture(&mut command, timeout_secs)).await
    }

    pub async fn prompt(&self, harness: &str, text: &str) -> Completed {
        self.prompt_extra(harness, text, &[]).await
    }

    pub async fn prompt_extra(&self, harness: &str, text: &str, extra: &[&str]) -> Completed {
        let workspace = self.workspace.display().to_string();
        let mut args: Vec<&str> = vec!["--harness", harness, "--cwd", &workspace, "--prompt", text];
        args.extend(extra.iter().copied());
        self.run_in(&args, &self.workspace.clone(), 30).await
    }

    pub async fn replay(&self, session_id: &str, after_seq: Option<i64>) -> Completed {
        let after;
        let mut args: Vec<&str> = vec!["--replay", session_id];
        if let Some(seq) = after_seq {
            after = seq.to_string();
            args.push("--after-seq");
            args.push(&after);
        }
        self.run(&args, 30).await
    }

    pub async fn replay_events(&self, session_id: &str, after_seq: Option<i64>) -> Vec<Value> {
        let completed = self.replay(session_id, after_seq).await;
        assert!(completed.success(), "replay failed: {}", completed.stderr);
        parse_jsonl(&completed.stdout)
    }

    pub fn fixture_diagnostics(&self) -> String {
        std::fs::read_to_string(&self.fixture_log).unwrap_or_default()
    }

    pub fn assert_clean_fixture(&self) {
        let log = self.fixture_diagnostics();
        assert!(log.is_empty(), "fixture violations: {log}");
    }

    pub fn harness_closed(&self) -> bool {
        harness_is_closed(&self.pid_file)
    }
}

pub async fn run_capture(command: &mut tokio::process::Command, timeout_secs: u64) -> Completed {
    show("start", &format!("{:?}", command.as_std()));
    let child = command.spawn().expect("spawn acpc");
    let waited = tokio::time::timeout(
        at_least_the_longest_wait(timeout_secs),
        child.shown_wait_with_output(),
    )
    .await;
    match waited {
        Ok(Ok(output)) => Completed {
            code: output.status.code(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        },
        Ok(Err(error)) => panic!("acpc spawn failed: {error}"),
        Err(_) => panic!("acpc did not end in time"),
    }
}

pub fn parse_jsonl(stdout: &str) -> Vec<Value> {
    stdout
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("valid jsonl row"))
        .collect()
}

pub fn session_notices(events: &[Value]) -> Vec<&str> {
    events
        .iter()
        .filter(|event| event["update"]["sessionUpdate"] == "session_notice")
        .filter_map(|event| event["update"]["message"].as_str())
        .collect()
}

pub fn harness_is_closed(pid_path: &Path) -> bool {
    let Ok(text) = std::fs::read_to_string(pid_path) else {
        return false;
    };
    let Ok(pid) = text.trim().parse::<u32>() else {
        return false;
    };
    !crate::process_alive(pid)
}

pub fn standard_scenario(
    world: &AcpcWorld,
    version: crate::fake_acp_spec::FakeVersion,
) -> Scenario {
    let mut scenario = match version {
        crate::fake_acp_spec::FakeVersion::V1 => Scenario::v1(),
        crate::fake_acp_spec::FakeVersion::V2 => Scenario::v2(),
    };
    scenario.session_id = "mock-session".into();
    scenario.expect_env = vec![crate::fake_acp_spec::EnvExpectation {
        name: CREDENTIAL_NAME.into(),
        value: CREDENTIAL_VALUE.into(),
    }];
    scenario.pid_file = Some(world.pid_file.display().to_string());
    scenario.log_file = Some(world.fixture_log.display().to_string());
    scenario.validate_initialize_hybrid = true;
    scenario.validate_cwd_absolute = true;
    scenario.expect_plain_mcp_boundary = true;
    scenario.validate_prompt_shape = true;
    scenario.prompt_at_most_once = true;
    scenario
}

pub struct WaitingLogin {
    process_id_file: PathBuf,
}

impl WaitingLogin {
    pub async fn take_process_id(&self) -> anyhow::Result<u32> {
        let written =
            crate::interactive::wait_for_file_content(&self.process_id_file, "\n", 10).await?;
        std::fs::remove_file(&self.process_id_file)?;
        Ok(written.trim().parse()?)
    }

    pub fn accept(&self) -> anyhow::Result<()> {
        std::fs::write(self.process_id_file.with_extension("acceptance"), "")?;
        Ok(())
    }

    pub fn refuse(&self, reason: &str) -> anyhow::Result<()> {
        let unfinished = self.process_id_file.with_extension("unfinished");
        std::fs::write(&unfinished, reason)?;
        std::fs::rename(unfinished, self.process_id_file.with_extension("refusal"))?;
        Ok(())
    }
}

const EARLIER_CONVERSATION_OPENING: &str = "<earlier_conversation>\n";
const EARLIER_CONVERSATION_CLOSING: &str = "\n</earlier_conversation>\n\n";

pub fn split_earlier_conversation(prompt: &str) -> (&str, &str) {
    prompt
        .split_once(EARLIER_CONVERSATION_OPENING)
        .and_then(|(_, rest)| rest.split_once(EARLIER_CONVERSATION_CLOSING))
        .unwrap_or_else(|| panic!("the prompt carries no earlier conversation: {prompt}"))
}
