#![expect(
    clippy::expect_used,
    clippy::print_stdout,
    reason = "the fixture stands in for a login command that prints its device code on stdout"
)]

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

fn main() -> ExitCode {
    let process_id_file = std::env::args_os().nth(1);
    let state = "0123456789".repeat(40);
    println!(
        "Visit https://auth.example.invalid/device?state={state}&end=yes and enter code: ABCD-1234"
    );
    std::io::stdout().flush().expect("flush mock login");
    if let Some(file) = process_id_file {
        std::fs::write(&file, format!("{}\n", std::process::id()))
            .expect("write mock login process id");
        let refusal = wait_for_refusal(&PathBuf::from(file).with_extension("refusal"));
        println!("{refusal}");
        return ExitCode::FAILURE;
    }
    std::thread::sleep(Duration::from_secs(1));
    println!("Authorized");
    ExitCode::SUCCESS
}

fn wait_for_refusal(file: &Path) -> String {
    (0..12_000)
        .find_map(|_| {
            std::thread::sleep(Duration::from_millis(50));
            std::fs::read_to_string(file).ok()
        })
        .unwrap_or_default()
}
