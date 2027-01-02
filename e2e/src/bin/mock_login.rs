#![expect(
    clippy::expect_used,
    clippy::print_stdout,
    reason = "the fixture stands in for a login command that prints its device code on stdout"
)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(50);

fn main() -> ExitCode {
    let process_id_file = PathBuf::from(
        std::env::args_os()
            .nth(1)
            .expect("a file for the process id"),
    );
    let state = "0123456789".repeat(40);
    println!(
        "Visit https://auth.example.invalid/device?state={state}&end=yes and enter code: ABCD-1234"
    );
    std::io::stdout().flush().expect("flush mock login");
    std::fs::write(&process_id_file, format!("{}\n", std::process::id()))
        .expect("write mock login process id");
    match wait_for_the_end(&process_id_file) {
        LoginEnd::Accepted => {
            println!("Authorized");
            ExitCode::SUCCESS
        }
        LoginEnd::Refused(reason) => {
            println!("{reason}");
            ExitCode::FAILURE
        }
    }
}

enum LoginEnd {
    Accepted,
    Refused(String),
}

fn wait_for_the_end(process_id_file: &Path) -> LoginEnd {
    let acceptance = process_id_file.with_extension("acceptance");
    let refusal = process_id_file.with_extension("refusal");
    for _ in 0..12_000 {
        if acceptance.exists() {
            return LoginEnd::Accepted;
        }
        if let Ok(reason) = std::fs::read_to_string(&refusal) {
            return LoginEnd::Refused(reason);
        }
        std::thread::sleep(TIME_BETWEEN_LOOKS);
    }
    LoginEnd::Refused("nobody ended the login".to_owned())
}
