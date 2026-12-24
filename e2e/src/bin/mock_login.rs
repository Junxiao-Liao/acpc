#![expect(
    clippy::expect_used,
    clippy::print_stdout,
    reason = "the fixture stands in for a login command that prints its device code on stdout"
)]

fn main() {
    use std::io::Write;

    println!("Visit https://auth.example.invalid/device and enter code: ABCD-1234");
    std::io::stdout().flush().expect("flush mock login");
    std::thread::sleep(std::time::Duration::from_secs(1));
    println!("Authorized");
}
