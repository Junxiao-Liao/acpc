#![expect(
    clippy::exit,
    clippy::print_stderr,
    clippy::print_stdout,
    reason = "the fixture stands in for the podman command, whose contract is its output streams and exit code"
)]

use std::process::exit;

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    exit(dispatch(&argv));
}

fn dispatch(argv: &[String]) -> i32 {
    let mut rest = argv;
    while let Some((first, tail)) = rest.split_first() {
        if first.starts_with("--") {
            rest = tail;
        } else {
            break;
        }
    }
    let Some((command, args)) = rest.split_first() else {
        eprintln!("mock podman: subcommand missing");
        return 2;
    };
    match command.as_str() {
        "info" => {
            println!("true");
            0
        }
        "rm" | "ps" => 0,
        "image" => {
            println!("sha256:{}", "0".repeat(64));
            0
        }
        "run" => run_container(args),
        other => {
            eprintln!("mock podman: unsupported subcommand {other}");
            2
        }
    }
}

fn run_container(args: &[String]) -> i32 {
    let Some(entry) = args.iter().position(|arg| arg == "--entrypoint") else {
        eprintln!("mock podman: run without --entrypoint");
        return 2;
    };
    let (Some(executable), Some(image)) = (args.get(entry + 1), args.get(entry + 2)) else {
        eprintln!("mock podman: malformed --entrypoint shape");
        return 2;
    };
    let rest = args.get(entry + 3..).unwrap_or(&[]);
    if let Some(cidfile) = args
        .iter()
        .position(|arg| arg == "--cidfile")
        .and_then(|index| args.get(index + 1))
        && std::fs::write(cidfile, "a".repeat(64)).is_err()
    {
        eprintln!("mock podman: cidfile write failed");
        return 2;
    }
    let mut environment = Vec::new();
    for token in args.iter().filter_map(|arg| arg.strip_prefix("--env=")) {
        let Some((name, value)) = token.split_once('=') else {
            eprintln!("mock podman: malformed --env token");
            return 2;
        };
        environment.push((name.to_owned(), value.to_owned()));
    }
    environment.push(("MOCK_IMAGE".to_owned(), image.clone()));
    replace_process(executable, rest, &environment)
}

#[cfg(unix)]
fn replace_process(executable: &str, args: &[String], environment: &[(String, String)]) -> ! {
    use std::os::unix::process::CommandExt;
    let mut command = std::process::Command::new(executable);
    command.args(args);
    for (name, value) in environment {
        command.env(name, value);
    }
    let error = command.exec();
    eprintln!("mock podman: exec {executable} failed: {error}");
    exit(2)
}

#[cfg(not(unix))]
fn replace_process(executable: &str, args: &[String], environment: &[(String, String)]) -> ! {
    let mut command = std::process::Command::new(executable);
    command.args(args);
    for (name, value) in environment {
        command.env(name, value);
    }
    match command.status() {
        Ok(status) => exit(status.code().unwrap_or(1)),
        Err(error) => {
            eprintln!("mock podman: spawn {executable} failed: {error}");
            exit(2)
        }
    }
}
