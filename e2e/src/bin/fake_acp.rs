#![expect(
    clippy::print_stderr,
    reason = "the fixture process reports an unusable scenario on stderr before it exits"
)]

use acpc_e2e::fake_acp_runtime;
use acpc_e2e::fake_acp_spec::Scenario;

#[tokio::main]
async fn main() {
    let inline = std::env::var("ACPC_FAKE_SCENARIO").ok();
    let file = std::env::var("ACPC_FAKE_SCENARIO_FILE").ok();
    let raw = match (inline, file) {
        (Some(json), _) => json,
        (None, Some(path)) => std::fs::read_to_string(&path).unwrap_or_else(|_| {
            eprintln!("fake_acp: scenario file unreadable: {path}");
            std::process::exit(2);
        }),
        (None, None) => {
            eprintln!("fake_acp: ACPC_FAKE_SCENARIO or ACPC_FAKE_SCENARIO_FILE required");
            std::process::exit(2);
        }
    };
    let scenario: Scenario = match serde_json::from_str(&raw) {
        Ok(scenario) => scenario,
        Err(error) => {
            eprintln!("fake_acp: invalid scenario: {error}");
            std::process::exit(2);
        }
    };
    fake_acp_runtime::run(scenario).await;
}
