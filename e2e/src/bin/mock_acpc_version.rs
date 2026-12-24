#![expect(
    clippy::print_stdout,
    reason = "the fixture stands in for the version command, whose contract is one line on stdout"
)]

fn main() {
    println!("acpc 9.9.9-test");
}
