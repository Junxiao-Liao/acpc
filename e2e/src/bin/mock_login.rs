#![expect(
    clippy::expect_used,
    clippy::print_stdout,
    reason = "the fixture stands in for a login command that prints its device code on stdout"
)]

use std::io::Write;
use std::time::Duration;

fn main() {
    let process_id_file = std::env::args_os().nth(1);
    let state = "0123456789".repeat(40);
    println!(
        "Visit https://auth.example.invalid/device?state={state}&end=yes and enter code: ABCD-1234"
    );
    std::io::stdout().flush().expect("flush mock login");
    if let Some(file) = process_id_file {
        std::fs::write(file, format!("{}\n", std::process::id()))
            .expect("write mock login process id");
        std::thread::sleep(Duration::from_secs(600));
    }
    std::thread::sleep(Duration::from_secs(1));
    println!("Authorized");
}
