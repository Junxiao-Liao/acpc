#![expect(
    clippy::exit,
    clippy::print_stderr,
    reason = "the fixture stands in for a harness command, whose failure contract is a diagnostic on stderr and an exit code"
)]

use std::process::exit;

fn main() {
    let argv: Vec<String> = std::env::args().collect();
    let (Some(scenario), Some(fake)) = (argv.get(1), argv.get(2)) else {
        eprintln!("container agent: scenario and fake acp path arguments required");
        exit(2);
    };
    replace_process(fake, scenario)
}

#[cfg(unix)]
fn replace_process(fake: &str, scenario: &str) -> ! {
    use std::os::unix::process::CommandExt;
    let error = std::process::Command::new(fake)
        .env("ACPC_FAKE_SCENARIO_FILE", scenario)
        .exec();
    eprintln!("container agent: exec {fake} failed: {error}");
    exit(2)
}

#[cfg(not(unix))]
fn replace_process(fake: &str, scenario: &str) -> ! {
    match std::process::Command::new(fake)
        .env("ACPC_FAKE_SCENARIO_FILE", scenario)
        .status()
    {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("container agent: spawn {fake} failed: {error}");
            exit(2)
        }
    }
}
